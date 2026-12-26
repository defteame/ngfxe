// SPDX-License-Identifier: MPL-2.0

//! The options judged late: parsed from their spellings when the session opens, at their point in the build, with the
//! run's lines and exit codes. Each function is pure; the session calls them in [`OpenStage`] order, so a run with two
//! bad options is refused for the first in that order.
//!
//! The grammars are the recorded ones to the byte, number syntax included ([`crate::cnum`]): `--adc 12=5 6=7` is two
//! readings (`strtoul` skips the space), `--battery nan` is a cell at 0.0 % (NaN passes both range checks),
//! `--sim pin:` is a card with its PIN disabled, and `--fold-at " , 5 ,"` is one fold.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_bytes::hex::unhex;
use ngfxe_desc::{Key, Keypad};
use ngfxe_emu_core::ResultCode;
use ngfxe_emu_proto::common::KeyId;
use ngfxe_emu_proto::payload::{ExitKind, OpenStage};

use crate::OpenError;
use crate::cnum;
use crate::count::parse_count;

// ---------------------------------------------------------------------------------------------------------------
// --keys

/// How a key behaves in a script.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum KeyKind {
    /// A key: released after its hold (3 M steps unless the script says).
    Key,
    /// A plug (the charger, a headset, the SIM out of its holder): it stays put unless given a hold.
    Plug,
}

/// One scripted edge: applied at item 17's inputs of the step that makes the count `at`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ScriptKey {
    /// The step count.
    pub at: u64,
    /// The key.
    pub key: KeyId,
    /// Pressed (plugged in) or released (pulled out).
    pub down: bool,
}

/// The key-event buffer: 256 slots, one kept back for the release of the power-on press.
pub const KEY_EVENTS_MAX: usize = 255;
/// The default hold, 3 M steps (115 ms: the key server rescans every 1,268,800 steps).
const KEY_HOLD_DEFAULT: u64 = 3_000_000;

/// `--keys STEP:KEY[:HOLD],…`: the edges in time order (equal steps in the order written), or `None` for a step or
/// hold that is not a count, a key `lookup` does not know, anything but a comma after a hold, or more than
/// [`KEY_EVENTS_MAX`] edges. Counts are read as every step count is (`60M`, `1.5G`); `at + hold` wraps at 2^64, as
/// recorded.
pub fn parse_keys(spec: &str, lookup: impl Fn(&str) -> Option<(KeyId, KeyKind)>) -> Option<Vec<ScriptKey>> {
    let b = spec.as_bytes();
    let mut ev: Vec<ScriptKey> = Vec::new();
    let mut s = 0usize;
    while s < b.len() {
        let (at, n) = parse_count(&spec[s..])?;
        if b.get(s + n) != Some(&b':') {
            return None;
        }
        s += n + 1;
        let name_at = s;
        while s < b.len() && b[s] != b':' && b[s] != b',' {
            s += 1;
        }
        let (key, kind) = lookup(&spec[name_at..s])?;
        let mut hold = KEY_HOLD_DEFAULT;
        let mut release = kind == KeyKind::Key;
        if b.get(s) == Some(&b':') {
            let (h, n) = parse_count(&spec[s + 1..])?;
            hold = h;
            s += 1 + n;
            release = true;
        }
        if ev.len() + 2 > KEY_EVENTS_MAX {
            return None;
        }
        ev.push(ScriptKey { at, key, down: true });
        if release {
            ev.push(ScriptKey {
                at: at.wrapping_add(hold),
                key,
                down: false,
            });
        }
        match b.get(s) {
            Some(b',') => s += 1,
            None => {}
            Some(_) => return None,
        }
    }
    // stable: equal steps stay in the order written
    ev.sort_by_key(|e| e.at);
    Some(ev)
}

/// A board key's [`KeyKind`], from [`Key::is_plug`].
#[must_use]
pub const fn key_kind(key: &Key) -> KeyKind {
    if key.is_plug() { KeyKind::Plug } else { KeyKind::Key }
}

/// `--keys` against a board's keypad; the refusal lists the board's keys.
///
/// # Errors
/// [`OpenStage::Keys`], exit 2.
pub fn keys(spec: &str, keypad: &Keypad) -> Result<Vec<ScriptKey>, OpenError> {
    let lookup = |name: &str| {
        let i = keypad.keys.iter().position(|k| k.name == name)?;
        let id = KeyId(u16::try_from(i).ok()?);
        Some((id, key_kind(&keypad.keys[i])))
    };
    parse_keys(spec, lookup).ok_or_else(|| keys_refusal(keypad.keys.iter().map(|k| k.name)))
}

/// The `--keys` refusal for a board with these key names.
fn keys_refusal<'a>(names: impl Iterator<Item = &'a str>) -> OpenError {
    let mut line =
        String::from("bad --keys (want STEP:KEY[:HOLD],...; steps may end in K/M/G; KEY is one of the board's:");
    for n in names {
        line.push(' ');
        line.push_str(n);
    }
    line.push(')');
    OpenError::new(OpenStage::Keys, ExitKind::Usage, line)
}

// ---------------------------------------------------------------------------------------------------------------
// --adc

/// A board's companion ADC: its channels and its reading's mask.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct AdcLimits {
    /// Channels, numbered from 0.
    pub channels: u32,
    /// The largest reading.
    pub mask: u32,
}

impl AdcLimits {
    /// The UEM's ADC (every UPP board's companion).
    pub const UEM: AdcLimits = AdcLimits {
        channels: 14,
        mask: 0x3FF,
    };
}

/// `--adc CH=VAL[,CH=VAL…]`: the readings in the order written (a later one of the same channel wins when applied).
/// Numbers are read as `strtoul(…, 0)` reads them: `0x` hex, `0` octal, white space and a sign skipped. After a value,
/// anything but a comma starts the next reading.
///
/// # Errors
/// [`OpenStage::Adc`], exit 2: `bad --adc` for a channel that is not a number or not followed by `=`; the long line
/// for a missing value or one out of range.
pub fn adc(spec: &str, limits: AdcLimits) -> Result<Vec<(u8, u16)>, OpenError> {
    let b = spec.as_bytes();
    let mut out = Vec::new();
    let mut q = 0usize;
    while q < b.len() {
        let (ch, n) = cnum::strtoul(&b[q..], 0);
        if n == 0 || b.get(q + n) != Some(&b'=') {
            return Err(OpenError::new(OpenStage::Adc, ExitKind::Usage, "bad --adc"));
        }
        q += n + 1;
        let (v, n) = cnum::strtoul(&b[q..], 0);
        if n == 0 || ch >= limits.channels || v > limits.mask {
            return Err(OpenError::new(
                OpenStage::Adc,
                ExitKind::Usage,
                format!(
                    "bad --adc (channel 0..{}, value 0..0x{:X})",
                    limits.channels.saturating_sub(1),
                    limits.mask
                ),
            ));
        }
        // both fit: ch < channels <= u32, v <= mask; cast to u8 and u16
        out.push((ch as u8, v as u16));
        q += n;
        if b.get(q) == Some(&b',') {
            q += 1;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// --battery

/// `--battery PCT`'s number: `strtod` over the whole spelling, 0..100, and NaN, which passes both range checks as
/// recorded. `None` for a refused number.
#[must_use]
pub fn battery_percent(spec: &str) -> Option<f64> {
    let (pct, n) = cnum::strtod(spec.as_bytes());
    // two comparisons, not a range test: NaN fails both and is taken, as recorded
    #[allow(clippy::manual_range_contains)]
    if n == 0 || n != spec.len() || pct < 0.0 || pct > 100.0 {
        return None;
    }
    Some(pct)
}

/// `--battery` against the board: the charge in ‰ as `(u32)(pct × 10 + 0.5)` under MSVC's x64 code
/// ([`cnum::f64_to_u32_msvc`]: NaN gives 0), or one refusal line for a bad number or a board that names no pack.
///
/// # Errors
/// [`OpenStage::Battery`], exit 2.
pub fn battery(spec: &str, board_names_pack: bool) -> Result<u32, OpenError> {
    match battery_percent(spec) {
        Some(pct) if board_names_pack => Ok(cnum::f64_to_u32_msvc(pct * 10.0 + 0.5)),
        _ => Err(OpenError::new(
            OpenStage::Battery,
            ExitKind::Usage,
            format!(
                "--battery wants a charge in percent, 0..100{}",
                if board_names_pack {
                    ""
                } else {
                    " (and this board names no pack)"
                }
            ),
        )),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// --sim

/// The SIM in the holder.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SimCard {
    /// `none`: the holder is empty.
    None,
    /// The built-in GSM 11.11 test card, with CHV1 enabled when a PIN is given.
    Mini {
        /// The PIN, when `pin:` gave a non-empty one (up to 8 bytes; the card does not check they are digits).
        pin: Option<String>,
    },
    /// `full`: the test card whose PIN, PIN2 and fixed dialling work.
    Full {
        /// The PIN asked for at power-on, when `full:` gave a non-empty one (as [`SimCard::Mini`]'s).
        pin: Option<String>,
    },
}

/// The longest PIN the built-in card stores.
pub const SIM_PIN_MAX: usize = 8;

/// `--sim mini|none|pin:NNNN|full[:NNNN]`.
///
/// # Errors
/// [`OpenStage::Sim`]: exit 2 for another spelling; exit 4 (`SIM card init failed`) for a PIN longer than
/// [`SIM_PIN_MAX`] bytes, as the card refuses it.
pub fn sim(spec: &str) -> Result<SimCard, OpenError> {
    if spec == "none" {
        return Ok(SimCard::None);
    }
    let (full, pin) = match (spec, spec.split_once(':')) {
        ("mini", _) => (false, ""),
        ("full", _) => (true, ""),
        (_, Some(("pin", p))) => (false, p),
        (_, Some(("full", p))) => (true, p),
        _ => {
            return Err(OpenError::new(
                OpenStage::Sim,
                ExitKind::Usage,
                "--sim wants mini, none, pin:NNNN or full[:NNNN]",
            ));
        }
    };
    if pin.len() > SIM_PIN_MAX {
        return Err(OpenError::new(
            OpenStage::Sim,
            ExitKind::Internal,
            "SIM card init failed",
        ));
    }
    let pin = (!pin.is_empty()).then(|| String::from(pin));
    Ok(if full {
        SimCard::Full { pin }
    } else {
        SimCard::Mini { pin }
    })
}

/// The `--sim` that asks for the plain card where `spec` asks for the full one with the same PIN; `None` for any other.
#[must_use]
pub fn plain_sim(spec: &str) -> Option<String> {
    match spec.strip_prefix("full")? {
        "" => Some(String::from("mini")),
        pin => pin.starts_with(':').then(|| format!("pin{pin}")),
    }
}

/// The `--sim` that asks for the full card where `spec` asks for the plain one with the same PIN ([`plain_sim`]'s other
/// way); `None` for any other.
#[must_use]
pub fn full_sim(spec: &str) -> Option<String> {
    match spec {
        "mini" => Some(String::from("full")),
        _ => spec.strip_prefix("pin:").map(|pin| format!("full:{pin}")),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// --fold-at

/// The cap on boot-guard folds.
pub const FOLD_AT_MAX: usize = 16;

/// `--fold-at N[,N…]`: the steps in the order written. Commas and spaces separate; each step is a count; a step
/// twice, more than [`FOLD_AT_MAX`], or none is refused.
///
/// # Errors
/// [`OpenStage::FoldAt`], exit 2.
pub fn fold_at(spec: &str) -> Result<Vec<u64>, OpenError> {
    let refuse = || {
        OpenError::new(
            OpenStage::FoldAt,
            ExitKind::Usage,
            format!("--fold-at {spec} is not a comma-separated step list"),
        )
    };
    let b = spec.as_bytes();
    let mut out: Vec<u64> = Vec::new();
    let mut p = 0usize;
    while p < b.len() {
        while matches!(b.get(p), Some(b',' | b' ')) {
            p += 1;
        }
        if p >= b.len() {
            break;
        }
        let (v, n) = parse_count(&spec[p..]).ok_or_else(refuse)?;
        if !matches!(b.get(p + n), None | Some(b',' | b' ')) {
            return Err(refuse());
        }
        if out.contains(&v) || out.len() >= FOLD_AT_MAX {
            return Err(refuse());
        }
        out.push(v);
        p += n;
    }
    if out.is_empty() {
        return Err(refuse());
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------------
// --expect-flash-sha256

/// `--expect-flash-sha256 H`: exactly 64 hex digits, either case. An empty spelling is no expectation.
///
/// # Errors
/// [`OpenStage::FlashCheck`], exit 6, `flash check failed: ERR_INVAL` (the check runs, then refuses its expectation).
pub fn expect_sha256(spec: &str) -> Result<Option<[u8; 32]>, OpenError> {
    if spec.is_empty() {
        return Ok(None);
    }
    unhex::<32>(spec)
        .map(Some)
        .ok_or_else(|| flash_check_refusal(ResultCode::ErrInval))
}

/// The flash check's refusal with the result's name.
#[must_use]
pub fn flash_check_refusal(result: ResultCode) -> OpenError {
    OpenError::new(
        OpenStage::FlashCheck,
        ExitKind::FlashCheckFailed,
        format!("flash check failed: {}", result.name()),
    )
}

// ---------------------------------------------------------------------------------------------------------------
// --lcd, --camera

/// Which panel `--lcd` asks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum PanelChoice<'a> {
    /// None given: the board's first panel (or none when the board lists none).
    BoardDefault,
    /// `none`: no panel on the link; the firmware takes its silent fallback.
    None,
    /// A panel of the display model's catalogue, by name.
    Named(&'a str),
}

/// `--lcd`'s choice.
#[must_use]
pub fn panel_choice(spec: Option<&str>) -> PanelChoice<'_> {
    match spec {
        None => PanelChoice::BoardDefault,
        Some("none") => PanelChoice::None,
        Some(name) => PanelChoice::Named(name),
    }
}

/// The name the run uses and hashes: the spelling, else the board's first panel, else `none`.
#[must_use]
pub fn panel_name<'a>(spec: Option<&'a str>, board_first: Option<&'a str>) -> &'a str {
    spec.or(board_first).unwrap_or("none")
}

/// The refusal of a panel the catalogue does not have.
#[must_use]
pub fn panel_refusal<'a>(name: &str, catalogue: impl Iterator<Item = &'a str>) -> OpenError {
    let mut line = format!("no panel named '{name}' (known panels:");
    for n in catalogue {
        line.push(' ');
        line.push_str(n);
    }
    line.push_str(", or none)");
    OpenError::new(OpenStage::Panel, ExitKind::Usage, line)
}

/// What `--camera` asks for.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum CameraScene<'a> {
    /// `pattern` or nothing: the built-in moving test card.
    Pattern,
    /// `none`: the module is taken off the board.
    None,
    /// `live`: the host's camera, its frames pushed while the machine runs; black until the first.
    Live,
    /// A PNG, BMP or binary PPM picture: the frontend decodes it (a `SessionInputs::camera`).
    File(&'a str),
}

/// `--camera`'s choice.
#[must_use]
pub fn camera_scene(spec: Option<&str>) -> CameraScene<'_> {
    match spec {
        None | Some(ngfxe_emu_proto::options::PATTERN) => CameraScene::Pattern,
        Some(ngfxe_emu_proto::options::CAMERA_NONE) => CameraScene::None,
        Some(ngfxe_emu_proto::options::LIVE) => CameraScene::Live,
        Some(f) => CameraScene::File(f),
    }
}

/// The refusal of `--camera` (anything but `none`) on a board without a camera.
#[must_use]
pub fn no_camera_refusal(board: &str) -> OpenError {
    OpenError::new(
        OpenStage::Camera,
        ExitKind::Usage,
        format!("board {board} has no camera for --camera"),
    )
}

// ---------------------------------------------------------------------------------------------------------------
// --fbus-tcp, --ir-tcp

/// Where a host link listens.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ListenAddr {
    /// The IPv4 address: 127.0.0.1 by default, 0.0.0.0 for `*`.
    pub ip: [u8; 4],
    /// The port (0: one the host chooses).
    pub port: u16,
}

/// `[ADDR:]PORT`: `PORT` alone listens on 127.0.0.1; `ADDR` is dotted IPv4, `localhost`, or `*`/`0.0.0.0` for
/// every interface. The port is read as `strtoul(…, 10)` reads it (white space and a sign read), the address as
/// `sscanf("%u.%u.%u.%u%c") == 4` reads it. `None` for a refusal.
#[must_use]
pub fn parse_listen(spec: &str) -> Option<ListenAddr> {
    let b = spec.as_bytes();
    let colon = b.iter().rposition(|&c| c == b':');
    let port_s = colon.map_or(b, |c| &b[c + 1..]);
    let (port, n) = cnum::strtoul(port_s, 10);
    if n == 0 || n != port_s.len() || port > 65535 {
        return None;
    }
    let mut ip = [127, 0, 0, 1];
    if let Some(c) = colon {
        let h = &b[..c];
        if h.is_empty() || h.len() >= 40 {
            return None;
        }
        if h == b"*" || h == b"0.0.0.0" {
            ip = [0; 4];
        } else if h != b"localhost" {
            let mut i = 0usize;
            for (k, part) in ip.iter_mut().enumerate() {
                if k > 0 {
                    if h.get(i) != Some(&b'.') {
                        return None;
                    }
                    i += 1;
                }
                let (v, n) = cnum::scan_unsigned(&h[i..], 10)?;
                *part = u8::try_from(v).ok()?;
                i += n;
            }
            if i != h.len() {
                return None; // sscanf's %c took a byte: 5 conversions, not 4
            }
        }
    }
    Some(ListenAddr { ip, port: port as u16 })
}

/// The refusal of a host link's address.
#[must_use]
pub fn listen_refusal(flag: &str, spec: &str) -> OpenError {
    let stage = if flag == "--ir-tcp" {
        OpenStage::IrTcp
    } else {
        OpenStage::FbusTcp
    };
    OpenError::new(
        stage,
        ExitKind::Usage,
        format!("{flag} {spec}: want PORT or ADDR:PORT (ADDR an IPv4 address, localhost or *)"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(name: &str) -> Option<(KeyId, KeyKind)> {
        match name {
            "1" => Some((KeyId(1), KeyKind::Key)),
            "power" => Some((KeyId(2), KeyKind::Key)),
            "charger" => Some((KeyId(3), KeyKind::Plug)),
            _ => None,
        }
    }

    #[test]
    fn keys_grammar_is_the_recorded_one() {
        let k = |at, key, down| ScriptKey {
            at,
            key: KeyId(key),
            down,
        };
        assert_eq!(
            parse_keys("250M:1,280M:power:3M", lookup),
            Some(alloc::vec![
                k(250_000_000, 1, true),
                k(253_000_000, 1, false),
                k(280_000_000, 2, true),
                k(283_000_000, 2, false)
            ])
        );
        assert_eq!(
            parse_keys("5:charger", lookup),
            Some(alloc::vec![k(5, 3, true)]),
            "a plug stays in"
        );
        assert_eq!(
            parse_keys("5:charger:10", lookup),
            Some(alloc::vec![k(5, 3, true), k(15, 3, false)])
        );
        assert_eq!(
            parse_keys("5:1,", lookup).map(|v| v.len()),
            Some(2),
            "a trailing comma ends it"
        );
        assert_eq!(parse_keys("", lookup), Some(alloc::vec![]));
        for bad in [",5:1", "5:1:", "5:bogus", "5", "5:1x", "5:1:3Mx", "x:1", "5:1,,6:1"] {
            assert_eq!(parse_keys(bad, lookup), None, "{bad}");
        }
        // sorted by step, stable: the release of the first press after the second press
        let v = parse_keys("10:1:100,20:power", lookup).unwrap();
        assert_eq!(v.iter().map(|e| e.at).collect::<Vec<_>>(), [10, 20, 110, 3_000_020]);
        // the buffer: 127 pressed keys fill 254 events; a 128th does not fit
        let many = |n: usize| (0..n).map(|i| format!("{i}:1")).collect::<Vec<_>>().join(",");
        assert_eq!(parse_keys(&many(127), lookup).map(|v| v.len()), Some(254));
        assert_eq!(parse_keys(&many(128), lookup), None);
    }

    #[test]
    fn adc_as_measured() {
        let ok = |s| adc(s, AdcLimits::UEM).map_err(|e| e.lines[0].clone());
        assert_eq!(ok("12=0x3FF"), Ok(alloc::vec![(12, 0x3FF)]));
        assert_eq!(ok("12=5 6=7"), Ok(alloc::vec![(12, 5), (6, 7)]));
        assert_eq!(ok("12=5,"), Ok(alloc::vec![(12, 5)]));
        assert_eq!(ok(""), Ok(alloc::vec![]));
        assert_eq!(ok("-4294967295=5"), Ok(alloc::vec![(1, 5)]));
        assert_eq!(ok("12=010"), Ok(alloc::vec![(12, 8)]));
        let short = Err(String::from("bad --adc"));
        let long = Err(String::from("bad --adc (channel 0..13, value 0..0x3FF)"));
        assert_eq!(ok("0x=5"), short);
        assert_eq!(ok("5=0x"), long);
        assert_eq!(ok("12=08"), short, "08 reads 0, then 8 lacks its =");
        assert_eq!(ok("12=5,,6=1"), short);
        assert_eq!(ok("12="), long);
        assert_eq!(ok("14=1"), long);
        assert_eq!(ok("12=0x400"), long);
        assert_eq!(ok("-4294967296=5"), long);
    }

    #[test]
    fn battery_as_measured() {
        for good in [
            "50", " 50", "50.0", "0x32", "0x1p5", "1e2", ".5", "5.", "+5", "-0", "nan", "NaN(123)", "100",
        ] {
            assert!(battery(good, true).is_ok(), "{good}");
        }
        for bad in ["50 ", "100.01", "-1", "inf", "0x", "1e", "1e+", "1e400", "nanx", ""] {
            assert!(battery(bad, true).is_err(), "{bad}");
        }
        assert_eq!(battery("nan", true), Ok(0));
        assert_eq!(battery("99.95", true), Ok(1000));
        assert_eq!(battery("0.05", true), Ok(1));
        assert_eq!(
            battery("50", false).unwrap_err().lines[0],
            "--battery wants a charge in percent, 0..100 (and this board names no pack)"
        );
    }

    #[test]
    fn sim_fold_sha_listen() {
        assert_eq!(sim("mini"), Ok(SimCard::Mini { pin: None }));
        assert_eq!(sim("pin:"), Ok(SimCard::Mini { pin: None }));
        assert_eq!(
            sim("pin:abcd"),
            Ok(SimCard::Mini {
                pin: Some(String::from("abcd"))
            })
        );
        let full = |pin: Option<&str>| {
            Ok(SimCard::Full {
                pin: pin.map(String::from),
            })
        };
        assert_eq!((full_sim("none"), full_sim("full")), (None, None));
        assert_eq!(sim("full"), full(None));
        assert_eq!(sim("full:"), full(None));
        assert_eq!(sim("full:2580"), full(Some("2580")));
        for (spec, plain) in [
            ("full", Some("mini")),
            ("full:2580", Some("pin:2580")),
            ("fuller", None),
            ("mini", None),
            ("pin:2580", None),
            ("none", None),
        ] {
            assert_eq!(plain_sim(spec).as_deref(), plain, "{spec}");
            if let Some(plain) = plain {
                assert_eq!(full_sim(plain).as_deref(), Some(spec));
            }
        }
        assert_eq!(sim("pin:123456789").unwrap_err().exit, ExitKind::Internal);
        assert_eq!(sim("full:123456789").unwrap_err().exit, ExitKind::Internal);
        assert_eq!(sim("fuller").unwrap_err().exit, ExitKind::Usage);
        assert_eq!(sim("Mini").unwrap_err().exit, ExitKind::Usage);
        assert_eq!(fold_at(" , 5 ,"), Ok(alloc::vec![5]));
        assert_eq!(fold_at("1M,2M 0x10"), Ok(alloc::vec![1_000_000, 2_000_000, 16]));
        for bad in ["", "5,5", ",", "5x", "1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17"] {
            assert!(fold_at(bad).is_err(), "{bad}");
        }
        assert_eq!(expect_sha256(""), Ok(None));
        assert!(expect_sha256(&"aB".repeat(32)).unwrap().is_some());
        assert!(expect_sha256(&"a".repeat(65)).is_err());
        for refused in ["a".repeat(63), "g".repeat(64), "+a".repeat(32), "é".repeat(32)] {
            let e = expect_sha256(&refused).unwrap_err();
            assert_eq!(
                (e.stage, e.exit),
                (OpenStage::FlashCheck, ExitKind::FlashCheckFailed),
                "{refused}"
            );
            assert_eq!(e.lines, ["flash check failed: ERR_INVAL"], "{refused}");
        }
        assert_eq!(
            parse_listen("80"),
            Some(ListenAddr {
                ip: [127, 0, 0, 1],
                port: 80
            })
        );
        assert_eq!(parse_listen("*:80"), Some(ListenAddr { ip: [0; 4], port: 80 }));
        assert_eq!(
            parse_listen("10.0.0.1:0"),
            Some(ListenAddr {
                ip: [10, 0, 0, 1],
                port: 0
            })
        );
        assert_eq!(parse_listen(" 1.2.3.4: +80").map(|a| a.port), Some(80));
        for bad in [
            "",
            ":80",
            "a:80",
            "1.2.3:80",
            "1.2.3.4x:80",
            "1.2.3.256:80",
            "80x",
            "65536",
            "-1",
        ] {
            assert_eq!(parse_listen(bad), None, "{bad}");
        }
    }
}
