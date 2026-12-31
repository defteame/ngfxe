// SPDX-License-Identifier: MPL-2.0

//! The value grammars of the flags checked as they are parsed, to the byte, number syntax included
//! (`ngfxe_emu_spec::cnum`). Each returns `None` (or `false`) exactly where the grammar refuses; `ngfxe run` turns that
//! into its own refusal line.

use ngfxe_bytes::hex::digit;
use ngfxe_emu_proto::options::{
    AbortAt, CellOptions, Content, FBUS_PAYLOAD_MAX, FarSpeech, FbusSend, FbusUntil, FbusWalk, Internet, JedecId,
    MMIO_WINDOWS_MAX, MmioWindow, NetHost, NetHostEvent, NetTime, PdchCoding, PdchSlots, REWIND_SLOTS_MAX, Rewind,
    SNAPSHOT_AT_MAX, SettingsFormat, SnapEvent, SnapshotPoint, SpeechCodec, WATCH_MAX,
};
use ngfxe_emu_proto::position::Notice;
use ngfxe_emu_proto::sms::{PARTS_MAX, Sender, parts, port_parts, sender};
use ngfxe_emu_proto::{broadcast, push, smart};
use ngfxe_emu_spec::cnum;
use ngfxe_emu_spec::count::{parse_count, parse_count_all};

/// A count that is not a step count (a threshold, a scale, a report's length), over the whole argument.
#[must_use]
pub fn count(s: &str) -> Option<u64> {
    parse_count_all(s)
}

/// A step-count option's value: a count up to `i64::MAX`.
#[must_use]
pub fn step_count(s: &str) -> Option<u64> {
    parse_count_all(s).filter(|&n| i64::try_from(n).is_ok())
}

/// An address or a register value: `strtoull(…, 0)` over the whole argument, 32 bits.
#[must_use]
pub fn address(s: &str) -> Option<u32> {
    let (v, n) = cnum::strtoull(s.as_bytes(), 0);
    if n == 0 || n != s.len() {
        return None;
    }
    u32::try_from(v).ok()
}

/// `--flash-id M:D:E`: `sscanf(v, "%x:%x:%x") == 3`, so white space before a number, a sign and
/// a `0x` are read and anything after the third number is ignored.
#[must_use]
pub fn flash_id(s: &str) -> Option<JedecId> {
    let b = s.as_bytes();
    let (mfr, i) = cnum::scan_unsigned(b, 16)?;
    let b = b.get(i..)?.strip_prefix(b":")?;
    let (dev, i) = cnum::scan_unsigned(b, 16)?;
    let b = b.get(i..)?.strip_prefix(b":")?;
    let (ext, _) = cnum::scan_unsigned(b, 16)?;
    Some(JedecId { mfr, dev, ext })
}

/// `--snapshot-at WHEN[,WHEN…]`, appended to `points` across every `--snapshot-at` flag. `false` for an empty token or
/// one of 64 bytes or more, an unknown event, a step that is not a whole count, more than [`SNAPSHOT_AT_MAX`] points,
/// or no point at all after this flag (an empty spelling is fine once an earlier flag gave one).
pub fn snapshot_at(points: &mut Vec<SnapshotPoint>, spec: &str) -> bool {
    for tok in spec_tokens(spec) {
        let Some(tok) = tok else {
            return false;
        };
        if points.len() >= SNAPSHOT_AT_MAX || tok.is_empty() || tok.len() >= 64 {
            return false;
        }
        let point = if tok.as_bytes()[0].is_ascii_digit() {
            match parse_count_all(tok) {
                Some(at) => SnapshotPoint { event: None, at },
                None => return false,
            }
        } else {
            let (name, num) = match tok.split_once('@') {
                Some((n, a)) => (n, Some(a)),
                None => (tok, None),
            };
            let Some(event) = SnapEvent::from_name(name.as_bytes()) else {
                return false;
            };
            let at = match num {
                Some(a) => match parse_count_all(a) {
                    Some(v) => v,
                    None => return false,
                },
                None => 0,
            };
            SnapshotPoint { event: Some(event), at }
        };
        points.push(point);
    }
    !points.is_empty()
}

/// The comma-separated tokens of `spec` as `--snapshot-at` walks them: a trailing comma ends the list, a leading
/// or doubled one is an empty token (`None` never appears: it is `Some("")`).
fn spec_tokens(spec: &str) -> impl Iterator<Item = Option<&str>> {
    let mut rest = Some(spec).filter(|s| !s.is_empty());
    core::iter::from_fn(move || {
        let s = rest?;
        match s.split_once(',') {
            Some((tok, after)) => {
                rest = Some(after).filter(|a| !a.is_empty());
                Some(Some(tok))
            }
            None => {
                rest = None;
                Some(Some(s))
            }
        }
    })
}

/// `--rewind N[:K]`: a capture every N steps (> 0), K slots (1..[`REWIND_SLOTS_MAX`]). Without `:K` the slots stay
/// `slots`, which an earlier `--rewind` may have set.
#[must_use]
pub fn rewind(spec: &str, slots: u32) -> Option<Rewind> {
    let (every, n) = parse_count(spec)?;
    if every == 0 {
        return None;
    }
    let rest = &spec[n..];
    let slots = match rest.strip_prefix(':') {
        Some(k) => {
            let (k, m) = parse_count(k)?;
            if m != spec.len() - n - 1 || k == 0 || k > u64::from(REWIND_SLOTS_MAX) {
                return None;
            }
            k as u32
        }
        None if rest.is_empty() => slots,
        None => return None,
    };
    Some(Rewind { every, slots })
}

/// `--abort-at STEP[:fetch]`: a step count > 0.
#[must_use]
pub fn abort_at(spec: &str) -> Option<AbortAt> {
    let (step, n) = parse_count(spec)?;
    if step == 0 {
        return None;
    }
    let fetch = match &spec[n..] {
        "" => false,
        ":fetch" => true,
        _ => return None,
    };
    Some(AbortAt { step, fetch })
}

/// `--net off|KEY=VAL,…`, applied to `cell` in order (`off` turns the cell off and keeps its values; anything else
/// turns it on). `false` for a pair without `=`, an unknown key, a value out of range or not wholly a number, or a name
/// too long. Beside the classic keys:
/// - the burst-level network's, read only by an LLE session's network: `ber` (0..=1,000,000 ppm), `seed`
///   (0..=2,147,483,647), `speech` (`idle`, `echo`, `seq`), `codec` (`fr`, `efr`, `amr12.2` … `amr4.75`: the codec the
///   network assigns a call) and `cs` (1 to 4: the PDCH's coding scheme);
/// - `internet` (`off`, `operator`, `host`: through the operator or this computer);
/// - `content` (`adapted`, the default, or `served`: what the operator's gateway does with a page);
/// - `poc` (`on`, `off`: the operator's push-to-talk service, which needs the internet);
/// - `relay` (`on`, `off`: the phone's own connections to the internet through the host, which needs `internet=host`;
///   the caller checks);
/// - `stream` (`on`, `off`: the operator's streaming server, which needs the internet on a GPRS cell; the caller
///   checks);
/// - `broadcast` (`on`, `off`: cell broadcast);
/// - `services` (`on`, `off`: call divert, call waiting, call barring and service codes);
/// - `mail` (`on`, `off`: the operator's mail service, which needs the internet on a GPRS cell; the caller checks);
/// - `sync` (`on`, `off`: the operator's Sync service, which needs the same);
/// - the network's time: `time` (`on`, the default, or `off`: MM INFORMATION carries it after each registration),
///   `clock` (seconds since 1970-01-01 00:00 UTC, 2000 to 2099: when the network's clock starts; by default
///   2026-01-01 00:00 UTC), `zone` (`+HH:MM` or `-HH:MM`, quarter hours from −12:00 to +14:00, daylight saving
///   included) and `dst` (0 to 2: the hours of daylight saving the zone holds).
pub fn net_cell(cell: &mut CellOptions, spec: &str) -> bool {
    if spec == "off" {
        cell.on = false;
        return true;
    }
    cell.on = true;
    let mut s = spec;
    while !s.is_empty() {
        let Some((k, rest)) = s.split_once('=') else {
            return false;
        };
        let (v, after) = match rest.split_once(',') {
            Some((v, a)) => (v, Some(a)),
            None => (rest, None),
        };
        if !net_kv(cell, k, v) {
            return false;
        }
        s = after.unwrap_or("");
    }
    true
}

/// `clock=`'s value: whole decimal seconds since 1970-01-01 00:00 UTC, from 2000 to 2099.
fn clock_seconds(v: &str) -> Option<u64> {
    if v.is_empty() || v.len() > 10 || !v.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let t: u64 = v.parse().ok()?;
    (NetTime::CLOCK_MIN..=NetTime::CLOCK_MAX).contains(&t).then_some(t)
}

/// `zone=`'s value: `+HH:MM` or `-HH:MM`, a whole number of quarter hours from −12:00 to +14:00, as quarter hours.
fn zone_quarters(v: &str) -> Option<i8> {
    let b = v.as_bytes();
    if b.len() != 6 || b[3] != b':' || !matches!(b[0], b'+' | b'-') {
        return None;
    }
    let two = |d: &[u8]| -> Option<i32> {
        d.iter()
            .all(u8::is_ascii_digit)
            .then(|| i32::from(d[0] - b'0') * 10 + i32::from(d[1] - b'0'))
    };
    let (h, m) = (two(&b[1..3])?, two(&b[4..6])?);
    if m % 15 != 0 || m >= 60 {
        return None;
    }
    let q = (h * 60 + m) / 15 * if b[0] == b'-' { -1 } else { 1 };
    let q = i8::try_from(q).ok()?;
    NetTime::ZONE_Q.contains(&q).then_some(q)
}

/// One `KEY=VALUE` of `--net`.
fn net_kv(c: &mut CellOptions, k: &str, v: &str) -> bool {
    let vb = v.as_bytes();
    match k {
        "name" | "short" => {
            let cap = if k == "name" { 32 } else { 16 };
            if vb.is_empty() || vb.len() >= cap {
                return false;
            }
            if k == "name" {
                c.name = String::from(v);
            } else {
                c.short_name = String::from(v);
            }
            return true;
        }
        "internet" => {
            return match Internet::from_name(v) {
                Some(i) => {
                    c.internet = i;
                    true
                }
                None => false,
            };
        }
        "poc" => {
            return match v {
                "on" => {
                    c.poc = true;
                    true
                }
                "off" => {
                    c.poc = false;
                    true
                }
                _ => false,
            };
        }
        "relay" => {
            return match v {
                "on" => {
                    c.relay = true;
                    true
                }
                "off" => {
                    c.relay = false;
                    true
                }
                _ => false,
            };
        }
        "stream" => {
            return match v {
                "on" => {
                    c.stream = true;
                    true
                }
                "off" => {
                    c.stream = false;
                    true
                }
                _ => false,
            };
        }
        "mail" | "sync" => {
            let on = match v {
                "on" => true,
                "off" => false,
                _ => return false,
            };
            *(if k == "mail" { &mut c.mail } else { &mut c.sync }) = on;
            return true;
        }
        "settings" => {
            return match v {
                "on" => {
                    c.settings = true;
                    true
                }
                "off" => {
                    c.settings = false;
                    true
                }
                _ => false,
            };
        }
        "broadcast" => {
            return match v {
                "on" => {
                    c.broadcast = true;
                    true
                }
                "off" => {
                    c.broadcast = false;
                    true
                }
                _ => false,
            };
        }
        "services" => {
            return match v {
                "on" => {
                    c.services = true;
                    true
                }
                "off" => {
                    c.services = false;
                    true
                }
                _ => false,
            };
        }
        "push" => {
            return match v {
                "on" => {
                    c.push = true;
                    true
                }
                "off" => {
                    c.push = false;
                    true
                }
                _ => false,
            };
        }
        "time" => {
            return match v {
                "on" => {
                    c.time.on = true;
                    true
                }
                "off" => {
                    c.time.on = false;
                    true
                }
                _ => false,
            };
        }
        "clock" => {
            return match clock_seconds(v) {
                Some(t) => {
                    c.time.clock = Some(t);
                    true
                }
                None => false,
            };
        }
        "zone" => {
            return match zone_quarters(v) {
                Some(q) => {
                    c.time.zone_q = q;
                    true
                }
                None => false,
            };
        }
        "content" => {
            return match Content::from_name(v) {
                Some(x) => {
                    c.content = x;
                    true
                }
                None => false,
            };
        }
        "speech" => {
            return match FarSpeech::from_name(v) {
                Some(f) => {
                    c.air.speech = f;
                    true
                }
                None => false,
            };
        }
        "codec" => {
            return match SpeechCodec::from_name(v) {
                Some(k) => {
                    c.air.codec = k;
                    true
                }
                None => false,
            };
        }
        "plmn" => {
            let Some(dash) = vb.iter().position(|&b| b == b'-') else {
                return false;
            };
            let mn = vb.len() - dash - 1;
            if dash != 3 || !(2..=3).contains(&mn) {
                return false;
            }
            let (a, b) = (&vb[..dash], &vb[dash + 1..]);
            if !a.iter().chain(b).all(u8::is_ascii_digit) {
                return false;
            }
            let num = |d: &[u8]| d.iter().fold(0u16, |n, &x| n * 10 + u16::from(x - b'0'));
            c.mcc = num(a);
            c.mnc = num(b);
            c.mnc3 = mn == 3;
            return true;
        }
        _ => {}
    }
    // a value of 24 bytes or more is refused, the rest read as `strtol` reads it; the whole value must be one number
    if vb.is_empty() || vb.len() >= 24 {
        return false;
    }
    let (x, n) = cnum::strtol(vb, 0);
    if n != vb.len() {
        return false;
    }
    let x = i64::from(x);
    match k {
        "arfcn" if (1..=124).contains(&x) => c.arfcn = x as u16,
        "bsic" if (0..=63).contains(&x) => c.bsic = x as u8,
        "lac" if (1..=0xFFFD).contains(&x) => c.lac = x as u16,
        "ci" if (0..=0xFFFF).contains(&x) => c.ci = x as u16,
        "rxlev" if (-120..=-20).contains(&x) => c.rxlev_dbm = x as i32,
        "answer" if (0..=600).contains(&x) => c.answer_ms = x as u32 * 1000,
        "gprs" if x == 0 || x == 1 => c.gprs = x == 1,
        "rac" if (0..=255).contains(&x) => c.rac = x as u8,
        "dst" if (0..=2).contains(&x) => c.time.dst = x as u8,
        "ber" if (0..=1_000_000).contains(&x) => c.air.ber_ppm = x as u32,
        "seed" if (0..=0x7FFF_FFFF).contains(&x) => c.air.seed = x as u32,
        "cs" => match PdchCoding::from_number(x) {
            Some(cs) => c.air.cs = cs,
            None => return false,
        },
        "slots" => match PdchSlots::from_number(x) {
            Some(slots) => c.air.slots = slots,
            None => return false,
        },
        _ => return false,
    }
    true
}

/// What a host event is (`--sms-in`, `--call-in`, `--hangup`, `--settings-in`, `--service-in`,
/// `--broadcast-in`, `--port-in`, `--smart-in`, `--flash-in`, `--position-in`, `--time-in`).
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum HostKind {
    /// `--sms-in STEP:FROM:TEXT`.
    Sms,
    /// `--call-in STEP:FROM`.
    Call,
    /// `--hangup STEP`.
    Hangup,
    /// `--settings-in STEP[:FORMAT]` (not a classic flag).
    Settings,
    /// `--service-in STEP:show|open:URL[ TEXT]` (not a classic flag).
    Service,
    /// `--broadcast-in STEP:TOPIC[/LANGUAGE]:TEXT` (not a classic flag).
    Broadcast,
    /// `--port-in STEP:FROM:PORT:TEXT` (not a classic flag).
    Port,
    /// `--smart-in STEP:FROM:KIND:CONTENT` (not a classic flag).
    Smart,
    /// `--flash-in STEP:FROM:TEXT` (not a classic flag).
    Flash,
    /// `--position-in STEP:NOTICE:FROM` (not a classic flag).
    Position,
    /// `--time-in STEP:CLOCK[,ZONE[,DST[,wait]]]` (not a classic flag).
    Time,
}

impl HostKind {
    /// What the refusal line says it wanted.
    #[must_use]
    pub const fn want(self) -> &'static str {
        match self {
            HostKind::Sms | HostKind::Flash => "STEP:FROM:TEXT",
            HostKind::Call => "STEP:FROM",
            HostKind::Hangup => "STEP[:NUMBER]",
            HostKind::Settings => {
                "STEP[:FORMAT], FORMAT ota, oma, oma-netwpin, oma-userpin, cp-netwpin, cp-userpin, cp-mms, ota-mms, \
                 internet, mms, ptt or all"
            }
            HostKind::Service => {
                "STEP:show:URL[ TEXT] or STEP:open:URL, URL a page's (http:// or https://), at most 480 octets"
            }
            HostKind::Broadcast => {
                "STEP:TOPIC[/LANGUAGE]:TEXT, TOPIC 0 to 999, LANGUAGE two small letters (en), TEXT of at most 15 pages"
            }
            HostKind::Port => "STEP:FROM:PORT:TEXT, PORT 1 to 65535",
            HostKind::Smart => {
                "STEP:FROM:KIND:CONTENT, KIND card (a vCard), entry (a vCalendar), tone (RTTTL, at most 120 notes), logo \
                 or group-logo (252 hexadecimal digits), picture (504 of them[ TEXT]) or bookmark (URL NAME)"
            }
            HostKind::Position => "STEP:NOTICE:FROM, NOTICE ask, ask-else-yes or tell",
            HostKind::Time => {
                "STEP:CLOCK[,ZONE[,DST[,wait]]], CLOCK in seconds since 1970 (2000 to 2099), ZONE +HH:MM or -HH:MM, DST 0, \
                 1 or 2"
            }
        }
    }
}

/// The network's step syntax: decimal digits with `u64` arithmetic that wraps, then at most one of `K`, `M`, `G` (upper
/// case only); a suffixed count that comes to 0 is refused (`0K`, and `5x`, whose unknown suffix multiplies by 0).
fn net_steps(s: &[u8]) -> Option<u64> {
    let mut v = 0u64;
    let mut i = 0usize;
    while i < s.len() && s[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add(u64::from(s[i] - b'0'));
        i += 1;
    }
    if i == 0 {
        return None;
    }
    if i < s.len() {
        let mult = match s[i] {
            b'K' => 1_000,
            b'M' => 1_000_000,
            b'G' => 1_000_000_000,
            _ => 0,
        };
        v = v.wrapping_mul(mult);
        if v == 0 || i + 1 != s.len() {
            return None;
        }
    }
    Some(v)
}

/// A host event of `kind`. A text comes from a number or a name and takes up to [`PARTS_MAX`] messages, a call from a
/// number ([`ngfxe_emu_proto::sms`]), a service message holds a page's address and a text
/// ([`ngfxe_emu_proto::push::service`]).
#[must_use]
pub fn net_host(kind: HostKind, spec: &str) -> Option<NetHostEvent> {
    let b = spec.as_bytes();
    let c1 = b.iter().position(|&x| x == b':');
    let c2 = c1.and_then(|a| b[a + 1..].iter().position(|&x| x == b':').map(|p| a + 1 + p));
    match kind {
        HostKind::Sms | HostKind::Flash => {
            let (c1, c2) = (c1?, c2?);
            let at = net_steps(&b[..c1])?;
            let (from, text) = (&spec[c1 + 1..c2], &spec[c2 + 1..]);
            if sender(from).is_none() || parts(text).count() > PARTS_MAX {
                return None;
            }
            let (from, text) = (String::from(from), String::from(text));
            let what = if kind == HostKind::Flash {
                NetHost::Flash { from, text }
            } else {
                NetHost::Sms { from, text }
            };
            Some(NetHostEvent { at, what })
        }
        HostKind::Call => {
            let c1 = c1?;
            if c2.is_some() {
                return None;
            }
            let at = net_steps(&b[..c1])?;
            let from = &spec[c1 + 1..];
            if sender(from) != Some(Sender::Number) {
                return None;
            }
            Some(NetHostEvent {
                at,
                what: NetHost::Call {
                    from: String::from(from),
                },
            })
        }
        HostKind::Hangup => {
            let Some(c1) = c1 else {
                return Some(NetHostEvent {
                    at: net_steps(b)?,
                    what: NetHost::Hangup,
                });
            };
            let peer = &spec[c1 + 1..];
            if sender(peer) != Some(Sender::Number) {
                return None;
            }
            Some(NetHostEvent {
                at: net_steps(&b[..c1])?,
                what: NetHost::HangupOf {
                    peer: String::from(peer),
                },
            })
        }
        HostKind::Settings => {
            if c2.is_some() {
                return None;
            }
            let (at, format) = match c1 {
                None => (net_steps(b)?, SettingsFormat::Network),
                Some(c1) => (net_steps(&b[..c1])?, SettingsFormat::from_name(&spec[c1 + 1..])?),
            };
            Some(NetHostEvent {
                at,
                what: NetHost::Settings { format },
            })
        }
        HostKind::Service => {
            let (c1, c2) = (c1?, c2?);
            let at = net_steps(&b[..c1])?;
            let opens = match &spec[c1 + 1..c2] {
                "show" => false,
                "open" => true,
                _ => return None,
            };
            let page = &spec[c2 + 1..];
            let (url, text) = page.split_once(' ').unwrap_or((page, ""));
            if push::service(url, text).is_err() || (opens && !text.is_empty()) {
                return None;
            }
            Some(NetHostEvent {
                at,
                what: NetHost::Service {
                    opens,
                    url: String::from(url),
                    text: String::from(text),
                },
            })
        }
        HostKind::Broadcast => {
            let (c1, c2) = (c1?, c2?);
            let at = net_steps(&b[..c1])?;
            let on = &spec[c1 + 1..c2];
            let (topic, language) = match on.split_once('/') {
                Some((_, "")) => return None,
                Some(both) => both,
                None => (on, ""),
            };
            if topic.is_empty() || !topic.bytes().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let (topic, text) = (topic.parse().ok()?, &spec[c2 + 1..]);
            broadcast::broadcast(topic, language, text).ok()?;
            Some(NetHostEvent {
                at,
                what: NetHost::Broadcast {
                    topic,
                    language: String::from(language),
                    text: String::from(text),
                },
            })
        }
        HostKind::Port => {
            let (c1, c2) = (c1?, c2?);
            let at = net_steps(&b[..c1])?;
            let from = &spec[c1 + 1..c2];
            let (port, text) = spec[c2 + 1..].split_once(':')?;
            if sender(from).is_none()
                || !port.bytes().all(|c| c.is_ascii_digit())
                || port_parts(text).count() > PARTS_MAX
            {
                return None;
            }
            Some(NetHostEvent {
                at,
                what: NetHost::Port {
                    from: String::from(from),
                    port: port.parse().ok().filter(|&p| p != 0)?,
                    text: String::from(text),
                },
            })
        }
        HostKind::Smart => {
            let (c1, c2) = (c1?, c2?);
            let at = net_steps(&b[..c1])?;
            let from = &spec[c1 + 1..c2];
            sender(from)?;
            let (kind, content) = spec[c2 + 1..].split_once(':')?;
            let kind = smart::Smart::from_name(kind)?;
            smart::smart(kind, content).ok()?;
            Some(NetHostEvent {
                at,
                what: NetHost::Smart {
                    from: String::from(from),
                    kind,
                    content: String::from(content),
                },
            })
        }
        HostKind::Position => {
            let (c1, c2) = (c1?, c2?);
            let from = &spec[c2 + 1..];
            sender(from)?;
            Some(NetHostEvent {
                at: net_steps(&b[..c1])?,
                what: NetHost::Position {
                    notice: Notice::from_name(&spec[c1 + 1..c2])?,
                    from: String::from(from),
                },
            })
        }
        HostKind::Time => {
            let c1 = c1?;
            let mut said = spec[c1 + 1..].split(',');
            let clock = clock_seconds(said.next()?)?;
            let zone_q = said.next().map_or(Some(0), zone_quarters)?;
            let dst = match said.next() {
                None | Some("0") => 0,
                Some("1") => 1,
                Some("2") => 2,
                Some(_) => return None,
            };
            let page = match said.next() {
                None => true,
                Some("wait") => false,
                Some(_) => return None,
            };
            said.next().is_none().then_some(NetHostEvent {
                at: net_steps(&b[..c1])?,
                what: NetHost::Time {
                    clock,
                    zone_q,
                    dst,
                    page,
                },
            })
        }
    }
}

/// The FBUS script's step syntax (its own, the `.scn` script's too): `strtod`, not negative (NaN passes), then an
/// optional `K`/`M`/`G` (either case), rounded to the nearest step as `(u64)(v + 0.5)` under the MSVC runtime
/// ([`cnum::steps_prefix`]). The value and the bytes read.
fn fbus_count(s: &str) -> Option<(u64, usize)> {
    cnum::steps_prefix(s.as_bytes())
}

/// `--fbus-send STEP:TYPE:HEX`: a step in the FBUS script's syntax, a type in hex (`strtoul(…, 16)`), then a payload of
/// hex pairs with ` `, `.`, `-` between them (1..[`FBUS_PAYLOAD_MAX`] bytes).
#[must_use]
pub fn fbus_send(spec: &str) -> Option<FbusSend> {
    let (at, n) = fbus_count(spec)?;
    let rest = spec.as_bytes().get(n..)?.strip_prefix(b":")?;
    let (t, m) = cnum::strtoul(rest, 16);
    if m == 0 || rest.get(m) != Some(&b':') || t > 0xFF {
        return None;
    }
    let mut payload = Vec::new();
    let mut p = &rest[m + 1..];
    while let Some(&c) = p.first() {
        if matches!(c, b' ' | b'.' | b'-') {
            p = &p[1..];
            continue;
        }
        let hi = digit(c)?;
        let lo = digit(*p.get(1)?)?;
        if payload.len() >= FBUS_PAYLOAD_MAX {
            return None;
        }
        payload.push(hi * 16 + lo);
        p = &p[2..];
    }
    if payload.is_empty() {
        return None;
    }
    Some(FbusSend {
        at,
        msg_type: t as u8,
        payload,
    })
}

/// `--fbus-until TYPE:MSG[:GRACE]`: two hex bytes and a grace in the FBUS script's step syntax (default 5 M).
#[must_use]
pub fn fbus_until(spec: &str) -> Option<FbusUntil> {
    let b = spec.as_bytes();
    let (t, n) = cnum::strtoul(b, 16);
    if n == 0 || b.get(n) != Some(&b':') || t > 0xFF {
        return None;
    }
    let r = &b[n + 1..];
    let (m, k) = cnum::strtoul(r, 16);
    if k == 0 || m > 0xFF {
        return None;
    }
    let after = &spec[n + 1 + k..];
    let grace = match after.strip_prefix(':') {
        Some(g) => {
            let (v, used) = fbus_count(g)?;
            if used != g.len() {
                return None;
            }
            v
        }
        None if after.is_empty() => 5_000_000,
        None => return None,
    };
    Some(FbusUntil {
        msg_type: t as u8,
        msg_id: m as u8,
        grace,
    })
}

/// `--fbus-walk STEP[:ID]`: a step in the FBUS script's syntax and an object id in hex (default `0001`).
#[must_use]
pub fn fbus_walk(spec: &str) -> Option<FbusWalk> {
    let (at, n) = fbus_count(spec)?;
    let rest = &spec[n..];
    let id = match rest.strip_prefix(':') {
        Some(idtext) => {
            let (id, m) = cnum::strtoul(idtext.as_bytes(), 16);
            if m == 0 || m != idtext.len() || id > 0xFFFF {
                return None;
            }
            id as u16
        }
        None if rest.is_empty() => 0x0001,
        None => return None,
    };
    Some(FbusWalk { at, id })
}

/// The probes' number: `strtoul(…, 0)`, 32 bits, the bytes read.
fn probe_u32(s: &[u8]) -> Option<(u32, usize)> {
    let (v, n) = cnum::strtoul(s, 0);
    (n > 0).then_some((v, n))
}

/// `--mmio-log A..B|A+LEN|A[,…]`: appended to `windows`, over every `--mmio-log` flag, at most [`MMIO_WINDOWS_MAX`].
/// `false` where it is refused.
pub fn mmio_windows(windows: &mut Vec<MmioWindow>, spec: &str) -> bool {
    let mut s = spec.as_bytes();
    while !s.is_empty() {
        let Some((lo, n)) = probe_u32(s) else {
            return false;
        };
        s = &s[n..];
        let hi = if s.starts_with(b"..") {
            let Some((hi, n)) = probe_u32(&s[2..]) else {
                return false;
            };
            s = &s[2 + n..];
            hi
        } else if s.first() == Some(&b'+') {
            let Some((len, n)) = probe_u32(&s[1..]) else {
                return false;
            };
            if len == 0 {
                return false;
            }
            s = &s[1 + n..];
            lo.wrapping_add(len).wrapping_sub(1)
        } else {
            lo
        };
        if hi < lo || windows.len() >= MMIO_WINDOWS_MAX {
            return false;
        }
        windows.push(MmioWindow { lo, hi });
        match s.first() {
            Some(b',') => s = &s[1..],
            None => {}
            Some(_) => return false,
        }
    }
    true
}

/// `--uem-log all|REGS`: ORed into `mask`, over every `--uem-log` flag. Registers and ranges `A-B`, 0..31. `false`
/// where it is refused (an empty spelling included).
pub fn uem_regs(mask: &mut u32, spec: &str) -> bool {
    if spec.is_empty() {
        return false;
    }
    if spec == "all" {
        *mask = u32::MAX;
        return true;
    }
    let mut s = spec.as_bytes();
    while !s.is_empty() {
        let (lo, n) = cnum::strtoul(s, 0);
        if n == 0 {
            return false;
        }
        s = &s[n..];
        let mut hi = lo;
        if s.first() == Some(&b'-') {
            let (h, m) = cnum::strtoul(&s[1..], 0);
            if m == 0 {
                return false;
            }
            hi = h;
            s = &s[1 + m..];
        }
        if lo > hi || hi > 31 {
            return false;
        }
        for r in lo..=hi {
            *mask |= 1 << r;
        }
        match s.first() {
            Some(b',') => s = &s[1..],
            None => {}
            Some(_) => return false,
        }
    }
    true
}

/// `--watch PC[,PC…]`: appended to `pcs` with bit 0 cleared, over every `--watch` flag, at most [`WATCH_MAX`]. `false`
/// where it is refused.
pub fn watches(pcs: &mut Vec<u32>, spec: &str) -> bool {
    let mut s = spec.as_bytes();
    while !s.is_empty() {
        let Some((pc, n)) = probe_u32(s) else {
            return false;
        };
        if pcs.len() >= WATCH_MAX {
            return false;
        }
        pcs.push(pc & !1);
        s = &s[n..];
        match s.first() {
            Some(b',') => s = &s[1..],
            None => {}
            Some(_) => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_addresses() {
        assert_eq!(step_count("0.5K"), Some(500));
        assert_eq!(step_count("60Q"), None);
        assert_eq!(step_count("9223372036854775807"), Some(i64::MAX as u64));
        assert_eq!(step_count("9223372036854775808"), None);
        assert_eq!(address("0x01A00000"), Some(0x01A0_0000));
        assert_eq!(address(" 5"), Some(5));
        assert_eq!(address("5 "), None);
        assert_eq!(address("-0"), Some(0));
        assert_eq!(address("-1"), None);
        assert_eq!(address("-18446744073709551615"), Some(1));
        assert_eq!(address("08"), None);
        assert_eq!(address("0x"), None);
        assert_eq!(address(""), None);
    }

    #[test]
    fn flash_id_is_scanf() {
        let j = |mfr, dev, ext| Some(JedecId { mfr, dev, ext });
        assert_eq!(flash_id("0089:8876:0001"), j(0x89, 0x8876, 1));
        assert_eq!(flash_id(" 89: 8876: 1junk"), j(0x89, 0x8876, 1));
        assert_eq!(flash_id("89:-fffffffff:1"), j(0x89, 1, 1));
        assert_eq!(flash_id("89:fffffffff:1"), j(0x89, u32::MAX, 1));
        assert_eq!(flash_id("89:8876:1:"), j(0x89, 0x8876, 1));
        for bad in [
            "0x:1:2",
            "89 :8876:1",
            "89:8876",
            "89:8876:",
            "g:1:2",
            "89:-:1",
            "89:0x 5:1",
        ] {
            assert_eq!(flash_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn snapshot_at_is_cs() {
        let mut p = Vec::new();
        assert!(snapshot_at(&mut p, "150M,nor-erase,dma@40M,off"));
        assert_eq!(p.len(), 4);
        assert_eq!(
            p[2],
            SnapshotPoint {
                event: Some(SnapEvent::Dma),
                at: 40_000_000
            }
        );
        assert!(snapshot_at(&mut p, ""), "an empty spelling after earlier points");
        assert!(snapshot_at(&mut p, "5,"), "a trailing comma");
        let mut q = Vec::new();
        for bad in ["", ",5", "5,,6", "step", "step@5", "5@3", "dma@", "bogus", "5x"] {
            q.clear();
            assert!(!snapshot_at(&mut q, bad), "{bad}");
        }
        q.clear();
        assert!(snapshot_at(&mut q, &["1"; 16].join(",")));
        assert!(!snapshot_at(&mut q, "1"), "a 17th point");
    }

    #[test]
    fn rewind_keeps_cs_slots() {
        assert_eq!(
            rewind("5M", 8),
            Some(Rewind {
                every: 5_000_000,
                slots: 8
            })
        );
        assert_eq!(
            rewind("5M:4", 8),
            Some(Rewind {
                every: 5_000_000,
                slots: 4
            })
        );
        assert_eq!(
            rewind("6M", 4),
            Some(Rewind {
                every: 6_000_000,
                slots: 4
            }),
            "an earlier K stays"
        );
        for bad in ["0", "5M:0", "5M:65", "5M:", "5Mx", "5M:4x", ""] {
            assert_eq!(rewind(bad, 8), None, "{bad}");
        }
        assert_eq!(
            abort_at("30M:fetch"),
            Some(AbortAt {
                step: 30_000_000,
                fetch: true
            })
        );
        assert_eq!(abort_at("0"), None);
        assert_eq!(abort_at("1:Fetch"), None);
    }

    #[test]
    fn net_cell_edits_in_order() {
        let mut c = CellOptions::default();
        assert!(
            !net_cell(&mut c, "name=Net, ok"),
            "a comma ends a name: ' ok' is not a pair"
        );
        assert!(net_cell(&mut c, "arfcn=5,plmn=244-005,name=Net"));
        assert_eq!(
            (c.arfcn, c.mcc, c.mnc, c.mnc3, c.name.as_str()),
            (5, 244, 5, true, "Net")
        );
        assert!(!net_cell(&mut c, "x=1"), "an unknown key");
        assert!(net_cell(&mut c, "off"));
        assert!(!c.on);
        assert!(net_cell(&mut c, "rxlev=-100"));
        assert!(c.on && c.rxlev_dbm == -100 && c.arfcn == 5);
        for bad in [
            "arfcn=125",
            "arfcn=5 ",
            "arfcn",
            "plmn=24-05",
            "gprs=2",
            "name=",
            "short=0123456789abcdef",
            "Off",
        ] {
            assert!(!net_cell(&mut CellOptions::default(), bad), "{bad}");
        }
        assert!(net_cell(&mut CellOptions::default(), ""));
        assert!(net_cell(&mut CellOptions::default(), "arfcn= 0x3E"));
    }

    /// The gateway's content setting: its own key, in any order, whatever the internet option.
    #[test]
    fn net_cell_takes_the_content_setting() {
        let mut c = CellOptions::default();
        assert_eq!(c.content, Content::Adapted);
        assert!(net_cell(&mut c, "content=served"));
        assert_eq!((c.content, c.internet), (Content::Served, Internet::Off));
        assert!(net_cell(&mut c, "gprs=1,internet=host"));
        assert_eq!(
            (c.content, c.internet),
            (Content::Served, Internet::Host),
            "a later --net leaves it"
        );
        assert!(net_cell(&mut c, "internet=operator,content=adapted"));
        assert_eq!((c.content, c.internet), (Content::Adapted, Internet::Operator));
        for bad in ["content=raw", "content=", "content=Served", "content=1"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The relay: its own key, on or off, in any order; the caller judges whether the internet carries it.
    #[test]
    fn net_cell_takes_the_relay() {
        let mut c = CellOptions::default();
        assert!(!c.relay);
        assert!(net_cell(&mut c, "relay=on,gprs=1,internet=host"));
        assert!(c.relay && c.gprs && c.internet == Internet::Host);
        assert!(net_cell(&mut c, "relay=off"));
        assert!(!c.relay);
        for bad in ["relay=1", "relay=", "relay=On", "relay=yes"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The streaming server: its own key, on or off, in any order; the caller judges whether the internet carries it.
    #[test]
    fn net_cell_takes_the_streaming_server() {
        let mut c = CellOptions::default();
        assert!(!c.stream);
        assert!(net_cell(&mut c, "stream=on,gprs=1,internet=operator"));
        assert!(c.stream && c.gprs && c.internet == Internet::Operator);
        assert!(c.stream_on());
        assert!(net_cell(&mut c, "stream=off"));
        assert!(!c.stream);
        for bad in ["stream=1", "stream=", "stream=On", "stream=yes"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The mail service: its own key, on or off, in any order; the caller judges whether the internet carries it.
    #[test]
    fn net_cell_takes_the_mail_service() {
        let mut c = CellOptions::default();
        assert!(!c.mail);
        assert!(net_cell(&mut c, "mail=on,gprs=1,internet=operator"));
        assert!(c.mail && c.mail_on());
        assert!(net_cell(&mut c, "mail=off"));
        assert!(!c.mail);
        for bad in ["mail=1", "mail=", "mail=On", "mail=yes"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The Sync service: a key of its own, on or off, apart from the mail service's.
    #[test]
    fn net_cell_takes_the_sync_service() {
        let mut c = CellOptions::default();
        assert!(!c.sync);
        assert!(net_cell(&mut c, "sync=on,gprs=1,internet=operator"));
        assert!(c.sync && c.sync_on() && !c.mail);
        assert!(net_cell(&mut c, "sync=off,mail=on"));
        assert!(!c.sync && c.mail);
        for bad in ["sync=1", "sync=", "sync=On"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The operator's settings by themselves: on by default, off for a phone that has them; no other word.
    #[test]
    fn net_cell_takes_the_operator_s_settings_off_and_on() {
        let mut c = CellOptions::default();
        assert!(c.settings);
        assert!(net_cell(&mut c, "gprs=1,internet=operator,settings=off"));
        assert!(!c.settings);
        assert!(net_cell(&mut c, "settings=on"));
        assert!(c.settings);
        for bad in ["settings=", "settings=1", "settings=Off"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The subscriber's services: their own key, on or off, on any cell.
    #[test]
    fn net_cell_takes_the_services() {
        let mut c = CellOptions::default();
        assert!(!c.services);
        assert!(net_cell(&mut c, "services=on"));
        assert!(c.services);
        assert!(net_cell(&mut c, "services=off"));
        assert!(!c.services);
        for bad in ["services=1", "services=", "services=On", "services=yes"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// Cell broadcast: off by default, on for `--broadcast-in`; no other word.
    #[test]
    fn net_cell_takes_cell_broadcast() {
        let mut c = CellOptions::default();
        assert!(!c.broadcast);
        assert!(net_cell(&mut c, "broadcast=on"));
        assert!(c.broadcast);
        assert!(net_cell(&mut c, "broadcast=off"));
        assert!(!c.broadcast);
        for bad in ["broadcast=", "broadcast=1", "broadcast=On"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The operator's push server: off by default, on for `--service-in`; no other word.
    #[test]
    fn net_cell_takes_the_push_server() {
        let mut c = CellOptions::default();
        assert!(!c.push);
        assert!(net_cell(&mut c, "gprs=1,internet=operator,push=on"));
        assert!(c.push);
        assert!(net_cell(&mut c, "push=off"));
        assert!(!c.push);
        for bad in ["push=", "push=1", "push=On"] {
            assert!(!net_cell(&mut c, bad), "{bad}");
        }
    }

    /// The network's time: on by default and off; a clock in seconds since 1970 between 2000 and 2099; a zone in
    /// quarter hours from −12:00 to +14:00 with its sign; daylight saving of 0 to 2 hours.
    #[test]
    fn net_cell_takes_the_network_s_time() {
        let mut c = CellOptions::default();
        assert_eq!(c.time, NetTime::default());
        assert!(c.time.on);
        assert!(net_cell(&mut c, "time=off"));
        assert!(!c.time.on);
        assert!(net_cell(&mut c, "time=on,clock=1765900000,zone=+05:45,dst=1"));
        assert_eq!(
            c.time,
            NetTime {
                on: true,
                clock: Some(1_765_900_000),
                zone_q: 23,
                dst: 1
            }
        );
        assert!(net_cell(&mut c, "zone=-12:00,clock=946684800"));
        assert_eq!((c.time.zone_q, c.time.clock), (-48, Some(946_684_800)));
        assert!(net_cell(&mut c, "zone=+14:00,clock=4102444799"));
        assert_eq!((c.time.zone_q, c.time.clock), (56, Some(4_102_444_799)));
        assert!(net_cell(&mut c, "zone=-00:00"));
        assert_eq!(c.time.zone_q, 0);
        for bad in [
            "time=1",
            "time=",
            "time=On",
            "clock=",
            "clock=946684799",
            "clock=4102444800",
            "clock=+1765900000",
            "clock=0x69420000",
            "clock=1765900000.5",
            "zone=02:00",
            "zone=+2:00",
            "zone=+02:10",
            "zone=+14:15",
            "zone=-12:15",
            "zone=+02-00",
            "zone=+0200",
            "dst=3",
            "dst=-1",
            "dst=",
        ] {
            assert!(!net_cell(&mut CellOptions::default(), bad), "{bad}");
        }
    }

    /// The burst-level network's keys: in range, whole numbers, the far end's three names.
    #[test]
    fn net_cell_takes_the_airs_keys() {
        let mut c = CellOptions::default();
        assert_eq!(c.air, ngfxe_emu_proto::options::AirOptions::default());
        assert!(net_cell(&mut c, "ber=46000,seed=0x7FFFFFFF,speech=echo,rxlev=-80"));
        assert_eq!(
            (c.air.ber_ppm, c.air.seed, c.air.speech, c.rxlev_dbm),
            (46_000, 0x7FFF_FFFF, FarSpeech::Echo, -80)
        );
        assert!(net_cell(&mut c, "speech=seq,ber=0"));
        assert_eq!((c.air.speech, c.air.ber_ppm), (FarSpeech::Sequence, 0));
        assert!(net_cell(&mut c, "speech=idle,ber=1000000,seed=0"));
        assert_eq!(c.air.speech, FarSpeech::Idle);
        // a number past a 32-bit `long` clamps to it, as every number of --net does (`strtol`)
        assert!(net_cell(&mut c, "seed=2147483648"));
        assert_eq!(c.air.seed, 0x7FFF_FFFF);
        // the codec the network assigns a call
        assert_eq!(c.air.codec, SpeechCodec::Fr);
        assert!(net_cell(&mut c, "codec=efr,speech=echo"));
        assert_eq!((c.air.codec, c.air.speech), (SpeechCodec::Efr, FarSpeech::Echo));
        assert!(net_cell(&mut c, "codec=amr5.9"));
        assert_eq!(c.air.codec, SpeechCodec::Amr5_9);
        assert!(net_cell(&mut c, "codec=fr"));
        assert_eq!(c.air.codec, SpeechCodec::Fr);
        // the PDCH's coding scheme, beside the codec and the internet
        assert_eq!(c.air.cs, PdchCoding::Cs1);
        assert!(net_cell(&mut c, "cs=4,gprs=1,codec=amr7.4,internet=host"));
        assert_eq!(
            (c.air.cs, c.gprs, c.air.codec, c.internet),
            (PdchCoding::Cs4, true, SpeechCodec::Amr7_4, Internet::Host)
        );
        assert!(net_cell(&mut c, "cs=2"));
        assert_eq!((c.air.cs, c.air.codec), (PdchCoding::Cs2, SpeechCodec::Amr7_4));
        assert!(net_cell(&mut c, "cs=0x3"));
        assert_eq!(c.air.cs, PdchCoding::Cs3);
        // the timeslots that carry packet data
        assert_eq!(c.air.slots, PdchSlots::One);
        assert!(net_cell(&mut c, "slots=3"));
        assert_eq!((c.air.slots, c.air.cs), (PdchSlots::Three, PdchCoding::Cs3));
        for bad in [
            "slots=0",
            "slots=5",
            "slots=",
            "cs=0",
            "cs=5",
            "cs=-1",
            "cs=",
            "cs=CS-2",
            "cs=2x",
            "codec=amr",
            "codec=EFR",
            "codec=",
            "codec=hr",
            "ber=1000001",
            "ber=-1",
            "ber=5%",
            "seed=-1",
            "seed=0x",
            "speech=Echo",
            "speech=",
            "speech=silence",
        ] {
            assert!(!net_cell(&mut CellOptions::default(), bad), "{bad}");
        }
    }

    #[test]
    fn host_events() {
        assert_eq!(
            net_host(HostKind::Sms, "5M:+123:hi: there").map(|e| e.at),
            Some(5_000_000)
        );
        assert!(net_host(HostKind::Sms, "5:123:").is_some(), "an empty text");
        let longest = "a".repeat(153 * PARTS_MAX);
        assert!(net_host(HostKind::Sms, &format!("5:123:{longest}")).is_some());
        assert!(
            net_host(HostKind::Sms, &format!("5:123:{longest}a")).is_none(),
            "a part too many"
        );
        assert!(
            net_host(HostKind::Sms, &format!("5:123:{longest}").replacen('a', "ї", 1)).is_none(),
            "UCS-2 holds less"
        );
        assert!(net_host(HostKind::Sms, "5:My Bank:x").is_some(), "a name");
        assert!(net_host(HostKind::Sms, "5:My-Bank:x").is_some(), "a name with a sign");
        for bad in [
            "5:My€Bank:x",
            "5:Abcdefghijkl:x",
            "5k:1:x",
            "0K:1:x",
            "1.5M:1:x",
            ":1:x",
            "5:1",
            "5::x",
        ] {
            assert!(net_host(HostKind::Sms, bad).is_none(), "{bad}");
        }
        assert!(net_host(HostKind::Call, "5:1:2").is_none());
        assert!(net_host(HostKind::Call, "5:+").is_none());
        assert!(
            net_host(HostKind::Call, "5:MyBank").is_none(),
            "a call comes from a number"
        );
        assert!(net_host(HostKind::Hangup, "0").is_some());
        assert!(net_host(HostKind::Hangup, "5:").is_none());
        assert!(net_host(HostKind::Hangup, "5:MyBank").is_none());
        for (spec, notice, from) in [
            ("5:ask:Taxi", Notice::AskElseNo, "Taxi"),
            ("5:ask-else-yes:+15551234", Notice::AskElseYes, "+15551234"),
            ("5:tell:Mum", Notice::Tell, "Mum"),
        ] {
            let from = String::from(from);
            let e = net_host(HostKind::Position, spec).unwrap();
            assert_eq!((e.at, e.what), (5, NetHost::Position { notice, from }));
        }
        for bad in [
            "5",
            "5:ask",
            "5:ask:",
            "5:yes:Taxi",
            "x:ask:Taxi",
            "5:ask:More than eleven",
        ] {
            assert!(net_host(HostKind::Position, bad).is_none(), "{bad}");
        }
        for (spec, zone_q, dst, page) in [
            ("5:1765900000", 0, 0, true),
            ("5:1765900000,+05:45", 23, 0, true),
            ("5:1765900000,-03:00,1", -12, 1, true),
            ("5:1765900000,-03:00,0,wait", -12, 0, false),
        ] {
            let e = net_host(HostKind::Time, spec).unwrap();
            let clock = 1_765_900_000;
            let what = NetHost::Time {
                clock,
                zone_q,
                dst,
                page,
            };
            assert_eq!((e.at, e.what), (5, what));
        }
        for bad in [
            "5",
            "5:",
            "5:946684799",
            "5:1765900000,",
            "5:1765900000,1",
            "5:1765900000,+02:00,3",
            "5:1765900000,+02:00,1,",
            "5:1765900000,+02:00,wait",
            "5:1765900000,+02:00,1,wait,",
            "x:1765900000",
        ] {
            assert!(net_host(HostKind::Time, bad).is_none(), "{bad}");
        }
        let of = net_host(HostKind::Hangup, "5:+15551234").unwrap();
        assert_eq!(
            (of.at, of.what),
            (
                5,
                NetHost::HangupOf {
                    peer: "+15551234".into()
                }
            )
        );
        let broadcast = |spec| match net_host(HostKind::Broadcast, spec).map(|e| (e.at, e.what)) {
            Some((at, NetHost::Broadcast { topic, language, text })) => Some((at, topic, language, text)),
            _ => None,
        };
        let s = String::from;
        assert_eq!(broadcast("5M:050:Area 1"), Some((5_000_000, 50, s(""), s("Area 1"))));
        assert_eq!(
            broadcast("5:40/en:At 10: rain"),
            Some((5, 40, s("en"), s("At 10: rain")))
        );
        for bad in ["5:50", "5:1000:x", "5::x", "5:+5:x", "5:40/:x", "5:40/eng:x", "5:40: "] {
            assert_eq!(broadcast(bad), None, "{bad}");
        }
        let port = |spec| match net_host(HostKind::Port, spec).map(|e| (e.at, e.what)) {
            Some((at, NetHost::Port { from, port, text })) => Some((at, from, port, text)),
            _ => None,
        };
        assert_eq!(
            port("5M:+15550100:5001:At 10: chess"),
            Some((5_000_000, s("+15550100"), 5001, s("At 10: chess")))
        );
        for bad in ["5:1:5001", "5::5001:x", "5:1:0:x", "5:1:65536:x", "5:1::x", "5:1:+5:x"] {
            assert_eq!(port(bad), None, "{bad}");
        }
        let smart = |spec| match net_host(HostKind::Smart, spec).map(|e| (e.at, e.what)) {
            Some((at, NetHost::Smart { from, kind, content })) => Some((at, from, kind.name(), content)),
            _ => None,
        };
        assert_eq!(
            smart("5M:+15550100:tone:Up:d=4:c,e"),
            Some((5_000_000, s("+15550100"), "tone", s("Up:d=4:c,e")))
        );
        for bad in [
            "5:+1:tone",
            "5:+1:tune:Up:d=4:c",
            "5::tone:Up:d=4:c",
            "5:+1:bookmark:a.operator Home",
        ] {
            assert_eq!(smart(bad), None, "{bad}");
        }
        let service = |spec| match net_host(HostKind::Service, spec).map(|e| (e.at, e.what)) {
            Some((at, NetHost::Service { opens, url, text })) => Some((at, opens, url, text)),
            _ => None,
        };
        assert_eq!(
            service("5M:show:http://a:80/b News: two"),
            Some((5_000_000, false, s("http://a:80/b"), s("News: two")))
        );
        assert_eq!(service("5:open:https://a/"), Some((5, true, s("https://a/"), s(""))));
        for bad in [
            "5:http://a/",
            "5:load:http://a/",
            "5:show:",
            "5:show:a.example",
            "5:open:http://a/ a text",
            "show:http://a/",
        ] {
            assert_eq!(service(bad), None, "{bad}");
        }
    }

    #[test]
    fn fbus_forms() {
        let s = fbus_send("60M:6D:00010044").unwrap();
        assert_eq!(
            (s.at, s.msg_type, s.payload.as_slice()),
            (60_000_000, 0x6D, &[0, 1, 0, 0x44][..])
        );
        assert_eq!(
            fbus_send("1e3:0x6D:00 01-02.03").map(|s| (s.at, s.payload.len())),
            Some((1000, 4))
        );
        for bad in [
            "60M:6D:",
            "60M:6D:0",
            "60M:100:00",
            "60M:6D:0g",
            "-1:6D:00",
            ":6D:00",
            "60M6D:00",
        ] {
            assert!(fbus_send(bad).is_none(), "{bad}");
        }
        assert_eq!(
            fbus_until("6D:45"),
            Some(FbusUntil {
                msg_type: 0x6D,
                msg_id: 0x45,
                grace: 5_000_000
            })
        );
        assert_eq!(fbus_until("6D:45:1M").map(|u| u.grace), Some(1_000_000));
        assert!(fbus_until("6D:45x").is_none());
        assert_eq!(fbus_walk("60M"), Some(FbusWalk { at: 60_000_000, id: 1 }));
        assert_eq!(fbus_walk("60M:0x10"), Some(FbusWalk { at: 60_000_000, id: 16 }));
        assert!(fbus_walk("60M:10000").is_none());
    }

    #[test]
    fn probes() {
        let mut w = Vec::new();
        assert!(mmio_windows(&mut w, "0x1000..0x1FFF,0x2000+16,0x3000"));
        assert_eq!(w[1], MmioWindow { lo: 0x2000, hi: 0x200F });
        assert!(!mmio_windows(&mut w, "5+0"));
        assert!(!mmio_windows(&mut w, "1.5"));
        assert!(mmio_windows(&mut Vec::new(), ""));
        let mut m = 0;
        assert!(uem_regs(&mut m, "1-4,0x11-0x13"));
        assert_eq!(m, 0b1110_0000_0000_0001_1110);
        assert!(!uem_regs(&mut m, ""));
        assert!(!uem_regs(&mut m, "32"));
        assert!(!uem_regs(&mut m, "4-1"));
        let mut pcs = Vec::new();
        assert!(watches(&mut pcs, "0x0134CF91,0x100"));
        assert_eq!(pcs, [0x0134_CF90, 0x100]);
        assert!(!watches(&mut pcs, "5x"));
    }
}
