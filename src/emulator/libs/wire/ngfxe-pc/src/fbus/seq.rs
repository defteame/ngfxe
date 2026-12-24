// SPDX-License-Identifier: MPL-2.0

//! The PC tools' sequences, request for request: gnokii's and Gammu's identify, gnokii's phonebook read and write and
//! SMS read, the Level 0–1 probes, and caller-built scripts ([`script`]) such as an install plan's Phonet requests.
//!
//! Times and timeouts are on the caller's clock: guest time in process; wall time on a socket, an upper bound on guest
//! time while the machine keeps to the wall clock. Timeouts: 3 s per model-request attempt while the phone may still
//! be starting, 10 s per request, 1.5 s of silence after a bad checksum, 6 s per refusal probe.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::time::Duration;

use serde::Serialize;

use super::decode::{PhonebookEntry, Sms, at, common_message, cstr, parse_phonebook, parse_sms, version_lines};
use ngfxe_bytes::hex::HexSpaced;
use ngfxe_phonet::fbus::{SEQ_ACK_MASK, SEQ_FIRST_FRAME};

use super::frame::{HEADER, build_frame};
use super::{Error, Link, Memory, Message};
use crate::io::secs;
use crate::sl;

fn hdr(rest: &[u8]) -> Vec<u8> {
    let mut v = HEADER.to_vec();
    v.extend_from_slice(rest);
    v
}

/// Rounds to `digits` decimals as std's `f64::round` would, which `core` lacks: half away from zero, a zero keeps its
/// sign. `x` must be finite and well inside `i64`'s range.
fn round(x: f64, digits: i32) -> f64 {
    let k = [1.0, 10.0, 100.0, 1000.0][digits.clamp(0, 3) as usize];
    let y = x * k;
    let t = y as i64 as f64; // toward zero
    let f = y - t; // exact: t is y without its fraction
    let r = if f >= 0.5 {
        t + 1.0
    } else if f <= -0.5 {
        t - 1.0
    } else if t == 0.0 {
        y * 0.0
    } else {
        t
    };
    r / k
}

/// What gnokii's identify found.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GnokiiIdentity {
    /// The IMEI.
    pub imei: String,
    /// The version block's first line (`V 6.34`).
    pub revision: String,
    /// Its date.
    pub date: String,
    /// The type designator.
    pub product: String,
    /// The model.
    pub model: String,
    /// The PPM letter.
    pub ppm: String,
    /// Seconds from the IMEI request to both answers.
    pub seconds: f64,
}

/// gnokii's GetModel, the version request.
const GET_MODEL: [u8; 3] = [0x07, 0x01, 0x00];

/// Whether the phone is there: GetModel as gnokii's `NK6510_Initialise()` (`nk6510.c`) repeats it until answered, 3 s
/// per attempt, up to `boot_timeout`.
///
/// # Errors
///
/// [`Error::NoAnswer`] when it went unanswered.
pub async fn get_model(link: &mut Link, boot_timeout: Duration) -> Result<(), Error> {
    let ver = hdr(&GET_MODEL);
    let deadline = link.now() + boot_timeout;
    loop {
        link.first = true; // each attempt is a new gnokii link
        link.send(0x1B, &ver);
        if link
            .wait(|m| m.typ == 0x1B && m.msgid() == Some(0x08), secs(3.0))
            .await
            .is_some()
        {
            return Ok(());
        }
        if link.now() > deadline {
            return Err(Error::NoAnswer(String::from(
                "the phone never answered GetModel (0x1B 07)",
            )));
        }
    }
}

/// gnokii's identify: [`get_model`], then `NK6510_Identify()` sends the IMEI and version requests back to back.
///
/// # Errors
///
/// [`Error::NoAnswer`] when GetModel, the IMEI or the version went unanswered.
pub async fn gnokii_identify(link: &mut Link, boot_timeout: Duration) -> Result<GnokiiIdentity, Error> {
    let ver = hdr(&GET_MODEL);
    let imei = hdr(&[0x00, 0x41]);
    get_model(link, boot_timeout).await?;
    let t0 = link.now();
    link.send(0x1B, &imei);
    link.send(0x1B, &ver);
    let a = link
        .wait(|m| m.typ == 0x1B && m.msgid() == Some(0x01), secs(10.0))
        .await;
    let b = link
        .wait(|m| m.typ == 0x1B && m.msgid() == Some(0x08), secs(10.0))
        .await;
    let (Some(a), Some(b)) = (a, b) else {
        return Err(Error::NoAnswer(String::from(
            "identify: the IMEI or the version went unanswered",
        )));
    };
    const W: &str = "gnokii's identify";
    let bl = usize::from(at(&b.payload, 9, W)?);
    let lines = version_lines(sl(&b.payload, 10, 10 + bl));
    let al = usize::from(at(&a.payload, 9, W)?);
    let line = |k: usize| lines.get(k).cloned().unwrap_or_default();
    Ok(GnokiiIdentity {
        imei: cstr(sl(&a.payload, 10, 10 + al)),
        revision: line(0),
        date: line(1),
        product: line(2),
        model: line(3),
        ppm: line(5),
        seconds: round((link.now() - t0).as_secs_f64(), 3),
    })
}

/// What Gammu's identify found. An `Option` field is `None` when its request went unanswered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct GammuIdentity {
    /// The firmware version without its `V `.
    pub firmware: String,
    /// Its date.
    pub date: String,
    /// The type designator.
    pub model: String,
    /// The name line.
    pub name: String,
    /// The PPM letter.
    pub ppm: String,
    /// The hardware version.
    pub hardware: Option<String>,
    /// The IMEI.
    pub imei: Option<String>,
    /// The whole original-IMEI answer, in hex.
    pub original_imei: String,
    /// The month of manufacture, `MM/YYYY`, or `no SIM card`.
    pub manufactured: String,
    /// The product code.
    pub product_code: Option<String>,
    /// The whole UEM-version answer, in hex (Gammu reads past its end).
    pub uem: String,
}

/// The string at byte 10 of the answer; `None` when unanswered.
async fn string_at(link: &mut Link, typ: u8, req: &[u8]) -> Result<Option<String>, Error> {
    match link.request(typ, req, None, None).await {
        Ok(a) => Ok(Some(if a.payload.len() > 10 {
            cstr(&a.payload[10..])
        } else {
            String::new()
        })),
        Err(Error::NoAnswer(_)) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Gammu's `identify`: the model and firmware by 0xD1 (`DCT3DCT4_GetModel`, 3 s per attempt, up to `boot_timeout`);
/// the subscription; PPM, hardware and IMEI by 0x1B, the original IMEI and the manufacture month by 0x42, the product
/// code by 0x1B; then `DCT4Info()`'s SIM-lock and UEM requests.
///
/// # Errors
///
/// [`Error::NoAnswer`] when 0xD1, or a request Gammu cannot do without, went unanswered.
pub async fn gammu_identify(link: &mut Link, boot_timeout: Duration) -> Result<GammuIdentity, Error> {
    let deadline = link.now() + boot_timeout;
    let d1 = hdr(&[0x03, 0x00]);
    let m = loop {
        link.seq = 0; // each attempt is a new gammu run
        link.send(0xD1, &d1);
        if let Some(m) = link.wait(|m| m.typ == 0xD2, secs(3.0)).await {
            break m;
        }
        if link.now() > deadline {
            return Err(Error::NoAnswer(String::from("the phone never answered 0xD1 03")));
        }
    };
    let lines = version_lines(sl(&m.payload, 4, m.payload.len()));
    let line = |k: usize| lines.get(k).cloned().unwrap_or_default();
    let first = line(0);
    let firmware = first.strip_prefix("V ").map_or_else(|| first.clone(), String::from);
    let (date, model, name) = (line(1), line(2), line(3));

    const W: &str = "Gammu's identify";
    link.send(0x10, &hdr(&[0x10, 0x07, 0x01, 0x02, 0x06, 0x0A, 0x14, 0x17, 0x39]));
    let ppm = link.request(0x1B, &hdr(&[0x07, 0x01, 0x00]), None, None).await?;
    let pl = usize::from(at(&ppm.payload, 9, W)?);
    let ppm = version_lines(sl(&ppm.payload, 10, 10 + pl)).pop().unwrap_or_default();
    let hardware = string_at(link, 0x1B, &[0x00, 0x03, 0x02, 0x07, 0x00, 0x02]).await?;
    let imei = string_at(link, 0x1B, &hdr(&[0x00, 0x41])).await?;
    let orig = link
        .request(0x42, &[0x00, 0x07, 0x02, 0x01, 0x00, 0x01], None, None)
        .await?;
    let month = link
        .request(0x42, &[0x00, 0x05, 0x02, 0x01, 0x00, 0x02], None, None)
        .await?;
    let p = &month.payload;
    let manufactured = if p.len() > 15 && p[7] != 0 {
        format!("{:02}/{:04}", p[13], u32::from(p[14]) * 256 + u32::from(p[15]))
    } else {
        String::from("no SIM card")
    };
    let product_code = string_at(link, 0x1B, &[0x00, 0x03, 0x04, 0x0B, 0x00, 0x02]).await?;
    for req in [hdr(&[0x12, 0x0D]), hdr(&[0x12, 0x0E]), hdr(&[0x0C])] {
        link.request(0x53, &req, None, None).await?;
    }
    let uem = link
        .request(0x1B, &[0x00, 0x03, 0x02, 0x07, 0x00, 0x08], None, None)
        .await?;
    Ok(GammuIdentity {
        firmware,
        date,
        model,
        name,
        ppm,
        hardware,
        imei,
        original_imei: HexSpaced(&orig.payload).to_string(),
        manufactured,
        product_code,
        uem: HexSpaced(&uem.payload).to_string(),
    })
}

/// gnokii's `--getphonebook MEMORY FIRST LAST`: each location's entry, or why there is none.
///
/// # Errors
///
/// [`Error::NoAnswer`] when a location went unanswered.
pub async fn read_phonebook(
    link: &mut Link,
    memory: Memory,
    first: u16,
    last: u16,
) -> Result<Vec<PhonebookEntry>, Error> {
    let mut out = Vec::new();
    for loc in first..=last {
        let req = hdr(&[
            0x07,
            0x01,
            0x01,
            0x00,
            0x01,
            0x02,
            memory.code(),
            0x00,
            0x00,
            0x00,
            0x00,
            (loc >> 8) as u8,
            loc as u8,
            0x00,
            0x00,
        ]);
        let m = link.request(0x03, &req, None, Some(&[0x08])).await?;
        let mut e = parse_phonebook(&m.payload)?;
        e.location = loc;
        out.push(e);
    }
    Ok(out)
}

/// A phonebook write's result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct WriteResult {
    /// The phone accepted it: the answer is not the error form 0x0F.
    pub ok: bool,
    /// The whole answer, in hex (byte 10 is the cause of a refusal).
    pub answer: String,
}

fn pack(kind: u8, data: &[u8]) -> Result<Vec<u8>, Error> {
    let n = u8::try_from(data.len() + 5).map_err(|_| Error::Malformed(String::from("a block too long")))?;
    let mut v = alloc::vec![kind, 0, 0, n, 0xFF];
    v.extend_from_slice(data);
    Ok(v)
}

fn len8(b: &[u8]) -> Result<u8, Error> {
    u8::try_from(b.len()).map_err(|_| Error::Malformed(String::from("a name or number too long")))
}

/// `NK6510_WritePhonebookLocation()`: a name block, the caller group (none), one general number.
///
/// # Errors
///
/// [`Error::NoAnswer`] when unanswered; [`Error::Malformed`] for a name or number too long for its block, or an
/// answer too short.
pub async fn write_phonebook(
    link: &mut Link,
    memory: Memory,
    location: u16,
    name: &str,
    number: &str,
) -> Result<WriteResult, Error> {
    let n: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let num: Vec<u8> = number.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut name_block = alloc::vec![len8(&n)?];
    name_block.extend_from_slice(&n);
    let mut num_block = alloc::vec![0x0A, 0, 0, 0, len8(&num)?];
    num_block.extend_from_slice(&num);
    let mut req = hdr(&[
        0x0B,
        0x00,
        0x01,
        0x01,
        0x00,
        0x00,
        0x10,
        0x02,
        memory.code(),
        (location >> 8) as u8,
        location as u8,
        0,
        0,
        0,
        0,
        0,
        0,
        0,
        3,
    ]);
    req.extend(pack(0x07, &name_block)?);
    req.extend(pack(0x1E, &[6, 0, 0x55])?);
    req.extend(pack(0x0B, &num_block)?);
    let m = link.request(0x03, &req, None, Some(&[0x0C])).await?;
    Ok(WriteResult {
        ok: at(&m.payload, 6, "the phonebook write's answer")? != 0x0F,
        answer: HexSpaced(&m.payload).to_string(),
    })
}

/// What `gnokii --getsms IN` read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SmsRead {
    /// Frames the folder list came in.
    pub folders_frames: usize,
    /// The Inbox's messages, both memories.
    pub messages: Vec<Sms>,
}

/// `gnokii --getsms IN`: the folder list, the Inbox's status in both memories, then each message's status and the
/// message.
///
/// # Errors
///
/// [`Error::NoAnswer`] when a request went unanswered (the phone ignores the folder list while receiving a message).
pub async fn read_sms(link: &mut Link) -> Result<SmsRead, Error> {
    const W: &str = "the Inbox's status";
    let folders = link
        .request(0x14, &hdr(&[0x12, 0x00, 0x00]), None, Some(&[0x13]))
        .await?;
    let mut out = SmsRead {
        folders_frames: folders.frames.len(),
        messages: Vec::new(),
    };
    for mem in [0x02u8, 0x01] {
        let st = link
            .request(
                0x14,
                &hdr(&[0x0C, mem, 0x02, 0x0F, 0x55, 0x55, 0x55]),
                None,
                Some(&[0x0D, 0x0B]),
            )
            .await?;
        let p = &st.payload;
        let count = if st.msgid() == Some(0x0D) {
            (usize::from(at(p, 6, W)?) << 8) | usize::from(at(p, 7, W)?)
        } else {
            0
        };
        for k in 0..count {
            let loc = (u16::from(at(p, 8 + 2 * k, W)?) << 8) | u16::from(at(p, 9 + 2 * k, W)?);
            let (hi, lo) = ((loc >> 8) as u8, loc as u8);
            link.request(0x14, &hdr(&[0x0E, mem, 0x02, hi, lo, 0x55, 0x55]), None, Some(&[0x0F]))
                .await?;
            let m = link
                .request(0x14, &hdr(&[0x02, mem, 0x02, hi, lo, 0x01, 0x00]), None, Some(&[0x03]))
                .await?;
            let mut e = parse_sms(&m.payload)?;
            e.memory = mem;
            e.location = loc;
            out.messages.push(e);
        }
    }
    Ok(out)
}

/// The first probe's ACK.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AckTiming {
    /// The sequence the ACK must carry.
    pub seq: String,
    /// Milliseconds to the ACK; `None`: no ACK.
    pub wall_ms: Option<f64>,
}

/// The first probe's answer.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AnswerTiming {
    /// Milliseconds to the answer; `None`: no answer.
    pub wall_ms: Option<f64>,
}

/// The bad-checksum probe.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BadChecksum {
    /// No ACK and no answer came in 1.5 s.
    pub silent: bool,
    /// The same frame with a good checksum was answered.
    pub retransmission_answered: bool,
}

/// A refusal probe: what was sent and what came back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Refusal {
    /// The type and payload sent (`99 00 01 00 01`).
    pub sent: String,
    /// The ACK's sequence byte, in hex.
    pub ack: Option<String>,
    /// The phone's answer, type and payload.
    pub answer: Option<String>,
    /// The answer is a `COMMON_MESSAGE`.
    pub common_message: bool,
    /// Its sub id, in hex.
    pub sub: Option<String>,
    /// Its status, in hex.
    pub status: Option<String>,
}

/// The segmentation probe: an answer longer than one frame.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Segmentation {
    /// Frames it came in.
    pub frames: usize,
    /// The largest payload of one frame.
    pub largest_block: usize,
    /// Each frame's frames-to-go.
    pub ftg: Vec<u8>,
    /// The first frame's sequence byte carries 0x40.
    pub first_seq_has_0x40: bool,
    /// The message's length.
    pub bytes: usize,
}

/// A request whose answer is longer than one frame, for the segmentation probe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LongRequest {
    /// The message type.
    pub typ: u8,
    /// The payload after the header (`00 01 00`).
    pub body: &'static [u8],
    /// The answer's message ids.
    pub answer: &'static [u8],
}

/// The SMS folder list (`14 00 01 00 12 00 00`), answered in several frames by a phone that keeps its messages in
/// folders.
pub const SMS_FOLDER_LIST: LongRequest = LongRequest {
    typ: 0x14,
    body: &[0x12, 0x00, 0x00],
    answer: &[0x13],
};

/// The Level 0–1 probes, as the PC sees them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conformance {
    /// A request ACKed …
    pub ack: AckTiming,
    /// … and answered.
    pub answer: AnswerTiming,
    /// A bad checksum, then its retransmission.
    pub bad_checksum: BadChecksum,
    /// A resource nobody serves.
    pub unknown_resource: Refusal,
    /// The same resource with an explicit receiver object.
    pub object_with_no_task: Refusal,
    /// A message id a served resource does not know.
    pub unknown_msgid: Refusal,
    /// An answer longer than one frame; `None` when none was asked for.
    pub segmentation: Option<Segmentation>,
}

/// Probe (3): one request on a clean slate, 6 s for an answer.
async fn probe(link: &mut Link, typ: u8, payload: &[u8]) -> Refusal {
    link.acks.clear();
    link.messages.retain(|m| m.typ != typ);
    let seq = link.send(typ, payload);
    let m: Option<Message> = link.wait(|m| m.typ == typ, secs(6.0)).await;
    let acked = link
        .acks
        .iter()
        .find(|a| a.typ == typ && a.seq & SEQ_ACK_MASK == seq & SEQ_ACK_MASK);
    let cm = m.as_ref().and_then(|m| common_message(&m.payload));
    Refusal {
        sent: format!("{typ:02X} {}", HexSpaced(payload)),
        ack: acked.map(|a| format!("{:02X}", a.seq)),
        answer: m.as_ref().map(|m| format!("{:02X} {}", m.typ, HexSpaced(&m.payload))),
        common_message: cm.is_some(),
        sub: cm.map(|c| format!("{:02X}", c.sub)),
        status: cm.and_then(|c| c.status).map(|s| format!("{s:02X}")),
    }
}

/// Probes FBUS Levels 0–1 from the PC: (1) a request is ACKed and answered; (2) a bad checksum is dropped silently
/// and the retransmission with a good one is acted on; (3) an unserved resource, the same with an explicit receiver
/// object, and an unknown message id get `COMMON_MESSAGE` 0xF0 or silence; (4) the answer to `long` (the tools pass
/// [`SMS_FOLDER_LIST`]) spans frames. With `long` `None`, for a phone with no answer longer than one frame, (4) is
/// left out.
///
/// # Errors
///
/// [`Error::NoAnswer`] when `long` went unanswered.
pub async fn conformance(link: &mut Link, long: Option<LongRequest>) -> Result<Conformance, Error> {
    let ver = hdr(&[0x07, 0x01, 0x00]);
    // (1)
    let t0 = link.now();
    let seq = link.send(0x1B, &ver);
    let m = link
        .wait(|m| m.typ == 0x1B && m.msgid() == Some(0x08), secs(10.0))
        .await;
    let ms = |t: Duration| round((t.saturating_sub(t0)).as_secs_f64() * 1000.0, 1);
    let ack = link
        .acks
        .iter()
        .find(|a| a.typ == 0x1B && a.seq == seq & SEQ_ACK_MASK)
        .map(|a| a.t);
    let ack = AckTiming {
        seq: format!("{:02X}", seq & SEQ_ACK_MASK),
        wall_ms: ack.map(ms),
    };
    let answer = AnswerTiming {
        wall_ms: m.as_ref().map(|m| ms(m.t)),
    };
    // (2)
    link.acks.clear();
    let seq = link.next_seq();
    let mut block = ver.clone();
    block.extend_from_slice(&[0x01, seq]);
    let good = build_frame(0x1B, &block);
    let mut bad = good.clone();
    if let Some(last) = bad.last_mut() {
        *last ^= 0xFF;
    }
    link.send_raw(&bad);
    let silent = link.wait(|m| m.typ == 0x1B, secs(1.5)).await.is_none() && link.acks.is_empty();
    link.send_raw(&good);
    let again = link
        .wait(|m| m.typ == 0x1B && m.msgid() == Some(0x08), secs(10.0))
        .await;
    let bad_checksum = BadChecksum {
        silent,
        retransmission_answered: again.is_some(),
    };
    // (3)
    let unknown_resource = probe(link, 0x99, &hdr(&[0x01])).await;
    let object_with_no_task = probe(link, 0x99, &[0x08, 0x01, 0x00, 0x01]).await;
    let unknown_msgid = probe(link, 0x1B, &hdr(&[0x7E])).await;
    // (4)
    let segmentation = match long {
        Some(r) => {
            let m = link.request(r.typ, &hdr(r.body), None, Some(r.answer)).await?;
            Some(Segmentation {
                frames: m.frames.len(),
                largest_block: m.frames.iter().map(|f| f.block.len() - 2).max().unwrap_or(0),
                ftg: m.frames.iter().map(super::Frame::ftg).collect(),
                first_seq_has_0x40: m.frames.first().is_some_and(|f| f.seq() & SEQ_FIRST_FRAME != 0),
                bytes: m.payload.len(),
            })
        }
        None => None,
    };
    Ok(Conformance {
        ack,
        answer,
        bad_checksum,
        unknown_resource,
        object_with_no_task,
        unknown_msgid,
        segmentation,
    })
}

/// One request and its answer (`ngfxe fbus send TYPE HEX`).
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Exchange {
    /// The answer's type, in hex.
    #[serde(rename = "type")]
    pub typ: String,
    /// Its payload, serialised and debug-printed as spaced lower-case hex.
    #[serde(serialize_with = "spaced_hex")]
    pub payload: Vec<u8>,
    /// The frames it came in.
    pub frames: usize,
}

fn spaced_hex<S: serde::Serializer>(payload: &[u8], s: S) -> Result<S::Ok, S::Error> {
    s.collect_str(&HexSpaced(payload))
}

impl fmt::Debug for Exchange {
    /// As derived, with the payload as hex text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Exchange")
            .field("typ", &self.typ)
            .field("payload", &HexSpaced(&self.payload).to_string())
            .field("frames", &self.frames)
            .finish()
    }
}

impl From<&Message> for Exchange {
    fn from(m: &Message) -> Exchange {
        Exchange {
            typ: format!("{:02X}", m.typ),
            payload: m.payload.clone(),
            frames: m.frames.len(),
        }
    }
}

/// Sends one message and waits for the phone's message of the same type.
///
/// # Errors
///
/// [`Error::NoAnswer`] when none came.
pub async fn exchange(link: &mut Link, typ: u8, payload: &[u8]) -> Result<Exchange, Error> {
    let m = link.request(typ, payload, None, None).await?;
    Ok(Exchange::from(&m))
}

/// How long a frame with no answer waits for its ACK, and how often it is sent.
const ACK_WAIT: (Duration, u32) = (Duration::from_secs(2), 3);

/// `ngfxe fbus reset`: the phone made ready for any tool, whatever the last one left behind.
///
/// - Its cable speaks FBUS again, where Nokia PC Suite left it a serial port ([`super::link::TO_FBUS`]).
/// - It sends the cable no more indications. Gammu asks for some, the phone keeps sending them to whoever comes next, and
///   gnokii fails on one it does not know.
/// - It expects sequence number 0 ([`super::link::closing_frame`]), which is where Gammu starts and never says so.
///
/// # Errors
///
/// [`Error::NoAnswer`] when the phone did not answer on the cable.
pub async fn reset(link: &mut Link) -> Result<(), Error> {
    let (typ, payload) = super::link::NO_INDICATIONS;
    link.to_fbus().await;
    for _ in 0..ACK_WAIT.1 {
        link.acks.clear();
        link.first = true;
        link.seq = 0;
        link.send(typ, &payload);
        if link
            .acked(typ, ACK_WAIT.0)
            .await
            .is_some_and(|a| a.seq & !SEQ_ACK_MASK == 0)
        {
            link.finish();
            return Ok(());
        }
    }
    Err(Error::NoAnswer(String::from("the phone did not answer on the cable")))
}

/// One request of a [`Script`] and the answer it waits for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Step {
    /// What the step does (the job's progress line).
    pub what: String,
    /// The message type (the resource).
    pub typ: u8,
    /// Its payload (the message after the frame header: `HEADER`, the message id, the data).
    pub payload: Vec<u8>,
    /// The answer's type (default the request's).
    pub reply: Option<u8>,
    /// The answer's message ids (default any).
    pub msgids: Option<Vec<u8>>,
    /// How long to wait for it.
    pub timeout: Duration,
    /// The content's bytes this request carries, counted as taken once the phone answers.
    pub carries: u64,
}

/// Phonet requests making one PC operation, such as an install plan's file-system put
/// (`docs/architecture/apps.md#content-install`), sent one at a time on a gnokii session, each waiting for its answer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Script {
    /// The requests, in order.
    pub steps: Vec<Step>,
    /// The content's size in bytes (the progress total); 0 when the script carries none.
    pub total: u64,
}

/// A script's answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ScriptResult {
    /// One per step.
    pub answers: Vec<Exchange>,
}

/// Runs a [`Script`] step by step: a note before each request, the content's progress after each answer.
///
/// # Errors
///
/// [`Error::NoAnswer`] naming the step that went unanswered.
pub async fn script(link: &mut Link, s: &Script) -> Result<ScriptResult, Error> {
    let mut out = ScriptResult { answers: Vec::new() };
    let mut done = 0u64;
    for (k, st) in s.steps.iter().enumerate() {
        link.io().note(&format!("{} ({} of {})", st.what, k + 1, s.steps.len()));
        let m = link
            .request_within(st.typ, &st.payload, st.reply, st.msgids.as_deref(), st.timeout)
            .await
            .map_err(|e| Error::NoAnswer(format!("{}: {e}", st.what)))?;
        done = done.saturating_add(st.carries);
        if s.total != 0 {
            link.io().progress(done.min(s.total), s.total);
        }
        out.answers.push(Exchange::from(&m));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    extern crate std;

    use alloc::format;
    use alloc::string::{String, ToString};
    use alloc::vec;

    use super::round;

    /// An `Exchange` serialises and debug-prints as if its payload were hex text.
    #[test]
    fn an_exchange_is_written_and_shown_as_its_hex() {
        mod text {
            use alloc::string::String;

            /// `Exchange` with a hex-text payload.
            #[derive(Debug, serde::Serialize)]
            pub(super) struct Exchange {
                #[serde(rename = "type")]
                pub(super) typ: String,
                pub(super) payload: String,
                pub(super) frames: usize,
            }
        }
        for payload in [vec![], vec![0x01, 0x00, 0x00, 0x83], (0..=255u8).collect()] {
            let bytes = super::Exchange {
                typ: String::from("6D"),
                payload,
                frames: 3,
            };
            let hex = text::Exchange {
                typ: bytes.typ.clone(),
                payload: ngfxe_bytes::hex::HexSpaced(&bytes.payload).to_string(),
                frames: bytes.frames,
            };
            assert_eq!(
                serde_json::to_string(&bytes).unwrap(),
                serde_json::to_string(&hex).unwrap()
            );
            assert_eq!(format!("{bytes:?}"), format!("{hex:?}"));
            assert_eq!(format!("{bytes:#?}"), format!("{hex:#?}"));
        }
        let e = super::Exchange {
            typ: String::from("1B"),
            payload: vec![0x01, 0x00, 0x00, 0x83],
            frames: 1,
        };
        assert_eq!(
            serde_json::to_string(&e).unwrap(),
            r#"{"type":"1B","payload":"01 00 00 83","frames":1}"#
        );
    }

    /// std's `(x * k).round() / k`, which `round` reproduces without std.
    fn std_round(x: f64, digits: i32) -> f64 {
        let k = [1.0, 10.0, 100.0, 1000.0][digits.clamp(0, 3) as usize];
        (x * k).round() / k
    }

    #[test]
    fn rounding_is_the_peer_s_before_it() {
        assert_eq!(
            round(1.2345, 3),
            1.235,
            "1.2345 × 1000 rounds to 1234.5 in binary: up, as the peer did"
        );
        assert_eq!(round(2.5, 0), 3.0);
        assert_eq!(round(-2.5, 0), -3.0);
        assert_eq!(round(0.05, 1), 0.1);
        assert_eq!(round(12.34, 1), 12.3);
        // the values the sequences round: seconds to 3 digits, milliseconds to 1, over a wide range
        let mut x = 0.0_f64;
        while x < 700.0 {
            for d in [1, 3] {
                assert_eq!(round(x, d).to_bits(), std_round(x, d).to_bits(), "round({x}, {d})");
                assert_eq!(round(-x, d).to_bits(), std_round(-x, d).to_bits(), "round(-{x}, {d})");
            }
            x += 0.000_123_7;
        }
    }
}
