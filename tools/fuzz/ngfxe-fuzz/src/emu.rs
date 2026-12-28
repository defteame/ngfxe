// SPDX-License-Identifier: MPL-2.0

//! The emulator's parsers: snapshots and their schema, the DR4T and LST1 traces, the scenario language, the session's
//! protocol, the replay log, `--keys` and the other option specs, the network's specs, the DSP translator's profile.

use ngfxe_cpu_arm::Arm7tdmiBe32;
use ngfxe_cpu_arm::mgba::lst1::{self, Lst1Reader};
use ngfxe_cpu_arm::mgba::lst1cmp;
use ngfxe_desc::Keypad;
use ngfxe_emu_core::Diag;
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_instruments::trace::{self, Dr4t};
use ngfxe_emu_proto::common::KeyId;
use ngfxe_emu_proto::options::SnapEvent;
use ngfxe_emu_proto::payload::{InputSupply, NetAnswer};
use ngfxe_emu_proto::{Command, Event, PcmHeader, Tag, decode_replay, decode_value, encode_replay_header};
use ngfxe_emu_script::scenario::{Scenario, ScenarioIo};
use ngfxe_emu_session::cnum;
use ngfxe_emu_session::spec::{self, AdcLimits, KeyKind};
use ngfxe_emu_state::diff::{self, DiffOptions};
use ngfxe_emu_state::schema::{self, Schema};
use ngfxe_emu_state::{Framing, Registry, Visitor, d4sn};

use crate::{pick, split_nul, take_u64, text};

/// Every section of a registry buffer kept as its bytes: a registry of them, registered in file order under each one's
/// own name and version, and a buffer for each, so the buffer loads and saves back byte for byte. `None`: a frame that
/// does not parse, a name that is not UTF-8, or one the registry refuses.
fn opaque_all(input: &[u8]) -> Option<(Registry, Vec<Vec<u8>>)> {
    let mut reg = Registry::new();
    let mut models = Vec::new();
    for s in Framing::new(input) {
        let s = s.ok()?;
        reg.register(core::str::from_utf8(s.name).ok()?, s.version).ok()?;
        models.push(Vec::new());
    }
    Some((reg, models))
}

/// The sections of [`opaque_all`] as the registry visits them: each its bytes, whole.
fn opaque(models: &mut [Vec<u8>]) -> impl FnMut(usize, &mut dyn Visitor) + '_ {
    |index, v| match models.get_mut(index) {
        Some(m) => v.rest(m),
        None => v.fail(ResultCode::ErrInval, format!("no model for section {index}")),
    }
}

/// A registry buffer's sections, each loaded as opaque bytes and saved back; the re-saved buffer must be a fixed point:
/// it frames, loads and re-saves byte for byte. The input itself need not, as framing reads a section name up to a
/// NUL, so a name whose length field counts a NUL and more re-saves shorter (the format's semantics, kept).
fn opaque_round_trip(payload: &[u8]) {
    if let Some((reg, mut models)) = opaque_all(payload)
        && reg.load(&mut opaque(&mut models), payload).is_ok()
    {
        let saved = reg
            .save(&mut opaque(&mut models))
            .expect("a registry that loaded saves");
        let (reg2, mut again) = opaque_all(&saved).expect("a re-saved registry buffer frames");
        reg2.load(&mut opaque(&mut again), &saved)
            .expect("a re-saved registry buffer loads");
        let twice = reg2
            .save(&mut opaque(&mut again))
            .expect("a re-saved registry buffer saves");
        assert!(twice == saved, "a re-saved registry buffer is not a fixed point");
    }
}

/// D4SN (`ngfxe_emu_state::d4sn`): the header, the identity check against the header's own identity, every section of
/// the payload loaded and re-saved (and of the bytes as a bare registry buffer), the schema reader's view of the file,
/// the section diff of the file with itself, and the phone's media out of it.
pub fn d4sn(data: &[u8]) {
    if let Ok(info) = d4sn::read_header(data, "fuzz")
        && let Ok((_, payload)) = d4sn::open(data, &info.id, "fuzz")
    {
        opaque_round_trip(payload);
    }
    opaque_round_trip(data);
    let _ = d4sn::File::parse(data, "fuzz");
    let _ = diff::buffers(data, data);
    let _ = ngfxe_emu_session::snapshot::media(data, &[], &mut |_| None);
}

/// The snapshot schema (the TSV of `ngfxe_emu_state::schema`): the text before the first NUL parsed, the bytes after it
/// read as a snapshot and checked and diffed against it.
pub fn snap_schema(data: &[u8]) {
    let (tsv, snap) = split_nul(data);
    let parsed = Schema::parse(&text(tsv));
    if let Ok(file) = d4sn::File::parse(snap, "fuzz") {
        let schema = parsed.as_ref().ok();
        if let Some(s) = schema {
            let _ = schema::check(&file, s, 64);
        }
        let _ = diff::files(&file, &file, schema, &DiffOptions::default());
    }
}

/// DR4T (`ngfxe_emu_instruments::trace`): a trace that reads writes back byte for byte; the boot-order check over it at
/// the deciding PC the first four bytes name; one record decoded.
pub fn dr4t(data: &[u8]) {
    let (pc, rest) = take_u64(data, 4);
    if let Ok(t) = Dr4t::read(rest) {
        assert!(t.write() == rest, "a DR4T that reads did not write back byte for byte");
        let _ = trace::boot_order::check(&t, pc as u32);
    }
    let _ = trace::decode(rest);
}

/// LST1 (`ngfxe_cpu_arm::mgba::lst1`): the header and up to 4,096 records, the comparison of the trace with itself, and
/// a replay on the core of up to 2,048 steps.
pub fn lst1(data: &[u8]) {
    if let Ok((_, mut r)) = Lst1Reader::open(data) {
        for _ in 0..4096 {
            match r.next_record() {
                Ok(Some(_)) => {}
                _ => break,
            }
        }
    }
    let _ = lst1cmp::compare(data, data);
    let _ = lst1::replay::<Arm7tdmiBe32, &[u8]>(data, &[], Some(2048));
}

/// A screen and keyboard that do nothing: the scenario parser asks only whether a key or a connector exists, and
/// every one does (a plug's words parse whatever they name).
struct NoIo;

impl ScenarioIo for NoIo {
    fn render(&mut self, rgb: &mut [u8]) {
        rgb.fill(0);
    }

    fn key(&mut self, _name: &str, _down: bool, _out: &mut Vec<Diag>) -> bool {
        true
    }

    fn plug_into(&self, _accessory: &str, connector: Option<&str>) -> Result<String, String> {
        Ok(String::from(connector.unwrap_or("connector")))
    }

    fn connector_known(&self, _connector: &str) -> bool {
        true
    }
}

/// The scenario language (`ngfxe_emu_script::scenario`), on an 8 × 4 screen: the parser allocates the screen twice,
/// and its size is the caller's, not the script's.
pub fn scenario(data: &[u8]) {
    let _ = Scenario::parse(data, 8, 4, &NoIo, "shots");
}

/// The session protocol (`ngfxe_emu_proto`): every decoder but the replay log's — a value decoded alone (the host's
/// answer to the internet port, a live input's kept blob; a command and an event, which carry every payload), the data
/// plane's PCM header and its tag, a snapshot event's name.
pub fn proto(data: &[u8]) {
    let _ = decode_value::<NetAnswer>(data);
    let _ = decode_value::<InputSupply>(data);
    let _ = decode_value::<Command>(data);
    let _ = decode_value::<Event>(data);
    let _ = PcmHeader::parse(data);
    let _ = Tag::of(data);
    let _ = SnapEvent::from_name(data);
}

/// The replay log (`NGRL`): the protocol's decoder; a decoded log's header (the session's options first) re-encodes to
/// one that decodes equal.
pub fn replay_log(data: &[u8]) {
    if let Ok((header, _)) = decode_replay(data) {
        let again = encode_replay_header(&header).expect("a decoded header encodes");
        assert!(
            decode_replay(&again).is_ok_and(|(h, records)| h == header && records.is_empty()),
            "a replay log's header did not survive a decode, encode, decode round trip"
        );
    }
}

/// A key lookup for `--keys`: two named keys, a plug, and every single character as a key of its own.
fn lookup(name: &str) -> Option<(KeyId, KeyKind)> {
    match name {
        "SEND" => Some((KeyId(1), KeyKind::Key)),
        "END" => Some((KeyId(2), KeyKind::Key)),
        "CHARGER" => Some((KeyId(3), KeyKind::Plug)),
        n if n.len() == 1 => Some((KeyId(u16::from(n.as_bytes()[0])), KeyKind::Key)),
        _ => None,
    }
}

/// `--keys` (`ngfxe_emu_session::spec::parse_keys`, with a lookup and with an empty keypad). The input's first four
/// bytes are skipped: they were a packed key code's, which went with the key packing, and the corpus reads as it did.
pub fn keys(data: &[u8]) {
    let (_, rest) = take_u64(data, 4);
    let t = text(rest);
    let _ = spec::parse_keys(&t, lookup);
    let _ = spec::keys(&t, &Keypad::NONE);
}

/// The bases the C runtime's `strtoul` family is called with.
const BASES: [u32; 6] = [0, 2, 8, 10, 16, 36];

/// The session's option specs (`ngfxe_emu_session::spec`: `--adc`, `--battery`, `--sim`, `--fold-at`,
/// `--expect-flash-sha256`, `--fbus-tcp`'s address) and the C runtime's number syntax under them (`cnum`, the
/// step counts).
pub fn session_spec(data: &[u8]) {
    let (sel, rest) = pick(data);
    let t = text(rest);
    let base = BASES[usize::from(sel >> 4) % BASES.len()];
    match sel % 10 {
        0 => {
            let _ = spec::adc(&t, AdcLimits::UEM);
        }
        1 => {
            let _ = spec::battery_percent(&t);
            let _ = spec::battery(&t, sel & 0x80 != 0);
        }
        2 => {
            let _ = spec::sim(&t);
        }
        3 => {
            let _ = spec::fold_at(&t);
        }
        4 => {
            let _ = spec::expect_sha256(&t);
        }
        5 => {
            let _ = spec::parse_listen(&t);
        }
        6 => {
            let _ = cnum::strtoul(rest, base);
            let _ = cnum::strtoull(rest, base);
            let _ = cnum::strtol(rest, base);
            let _ = cnum::scan_unsigned(rest, base);
            let _ = cnum::strtod(rest);
        }
        7 => {
            // the script languages' readings: the same functions (the selector keeps its meaning, so the corpus reads
            // as it did)
            let _ = cnum::strtoull(rest, base);
            let _ = cnum::strtoul(rest, base);
            let _ = cnum::strtod(rest);
            let _ = cnum::steps_prefix(rest);
        }
        _ => {
            let _ = ngfxe_emu_spec::count::parse_count(&t);
            let _ = ngfxe_emu_spec::count::parse_count_all(&t);
        }
    }
}

/// The DSP translator's profile (`XLP3`), which a phone's folder (or the browser's storage) keeps and its duplicates
/// carry (`ngfxe_xlat_c55x::cache`): one profile, profiles back to back and the file of a phone with two DSPs (`XLPD`,
/// `ngfxe_xlat_c55x::phone_profile`). A profile that reads writes back to the bytes it was read from.
pub fn xlat_profile(data: &[u8]) {
    use ngfxe_xlat_c55x::cache::{parse_profile, parse_profiles, profile_bytes};
    if let Some(e) = parse_profile(data) {
        let again = profile_bytes(&e);
        assert!(
            data.starts_with(&again),
            "a profile of {} entries that read did not write back to its bytes",
            e.len()
        );
    }
    let _ = parse_profiles(data);
    let _ = ngfxe_xlat_c55x::phone_profile::phone_profile_parts::<2>(data, &[]);
}
