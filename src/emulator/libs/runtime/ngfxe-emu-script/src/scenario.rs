// SPDX-License-Identifier: MPL-2.0

//! The scripted user (`--scenario`): keys pressed when the screen says so, checkpoints that wait for a screen instead
//! of pinning a step. Existing scripts depend on the `.scn` parse exactly (the C library's `strtod` step counts,
//! `strtoul`/`strtoull` numbers, the 512-byte line, 24 tokens a line, every refusal and its message), on the poll
//! cadence, and on the `SCN` lines, the screen hash and the snapshot's `scenario` section (v1, optional), byte for
//! byte.
//!
//! # The language (one command per line, `#` comments)
//!
//! `screen NAME [region=X,Y,W,H] [still=X,Y,W,H] [expect=H[,H…]] [settle=S] [timeout=S] [new]` ·
//! `key NAME [hold=S] [gap=S]` · `press NAME [gap=S]` · `release NAME [gap=S]` · `wait S` ·
//! `plug ACCESSORY [into CONNECTOR] [gap=S]` · `unplug CONNECTOR [gap=S]` · `sensor ID VALUE` ·
//! `mark NAME [region=…]` · `off [timeout=S]` · `end`. Steps take `K`/`M`/`G`; the `*` and `#` keys are `star` and
//! `hash`.
//!
//! Regions: `region=` and `still=` are in the coordinates of the firmware's frame ([`ScnView`]), the picture the phone
//! draws. Where the view shows more than the frame (the colour phones' glass, a one-pixel border round it), a region is
//! offset into the view, so it hashes the same pixels as on a view that is the frame, and the `SCN` lines name it as
//! the script wrote it. A region must fit the frame. A checkpoint without a region takes the whole view, border and
//! all.
//!
//! Sensors: `sensor 256 900` sets a part of the phone at once; the id is decimal or `0x…`, the value signed. The 5140's
//! compass takes 256 (the heading, tenths of a degree), 257 (the field, milligauss) and 258 (a turn, tenths of a degree
//! a second); its thermometer takes 259 (tenths of a degree Celsius). A phone with no part taking the id fails the run
//! there.
//!
//! Plugs: `plug charger` puts an accessory into the board's connector that takes it (`into charger-jack` names the
//! connector, needed where two take it); `unplug pop-port` pulls out whatever is in one. Both use the ids of
//! `Board::connectors` and the accessories' catalogue, and do nothing where nothing changes. A plug's key works too:
//! `press headset` toggles the plug, as an interactive frontend's key does. A plug key is never released: the parse
//! refuses `release charger` and names the word to use.
//!
//! # Where the runner calls it
//!
//! | When | Call |
//! |---|---|
//! | item 17's scenario cadence, when the step count is a multiple of 262,144 (and the off branch's polls) | [`Scenario::poll`] with the count and the panel's frame generation |
//! | the end of the run | [`Scenario::finish`] with whether the phone switched itself off; exit 3 unless it passed |
//! | snapshots | the optional `scenario` section ([`Scenario::visit`], [`STATE_VERSION`]) |
//!
//! The engine reaches the machine only through [`ScenarioIo`]: the view's pixels, keys by board name (with the
//! interactive semantics), plugs, sensors, the power state and screenshot requests.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_desc::{Connector, Keypad};
use ngfxe_digest::fnv::{FNV1A64_OFFSET, fnv1a64};
use ngfxe_digest::fold::screen_hash;
use ngfxe_emu_core::{Diag, ResultCode};
use ngfxe_emu_proto::payload::ScenarioKind;
use ngfxe_emu_spec::cnum;
use ngfxe_emu_state::{Skip, Visit, Visitor};

use crate::{keys, say};

/// Commands in a script, at most.
const MAX_CMDS: usize = 1024;
/// Expected hashes per checkpoint, at most.
const MAX_EXPECT: usize = 8;
/// A name's buffer, with its NUL: a name has at most 47 characters.
const NAME_CAP: usize = 48;
/// The default settle window, one second of machine time.
const SETTLE_DEFAULT: u64 = 26_000_000;
/// The default timeout.
const TIMEOUT_DEFAULT: u64 = 600_000_000;
/// The default hold and gap.
const HOLD_DEFAULT: u64 = 3_000_000;
/// The `scenario` section's version.
pub const STATE_VERSION: u32 = 1;
/// A script file, at most: 65,535 bytes.
const FILE_MAX: usize = 65_535;
/// The `--scenario-shots` directory's buffer, with its NUL: 511 bytes are kept.
const SHOTS_CAP: usize = 512;
/// The frontend's error buffer, with its NUL: a refusal is cut to 299 bytes.
pub const ERR_CAP: usize = 300;

/// A command. Its values are fixed: the script's identity folds them ([`Scenario::script_fnv`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum ScnOp {
    /// `screen`.
    Screen = 1,
    /// `key`.
    Key = 2,
    /// `wait`.
    Wait = 3,
    /// `mark`.
    Mark = 4,
    /// `off`.
    Off = 5,
    /// `end`.
    End = 6,
    /// `press`.
    Press = 7,
    /// `release`.
    Release = 8,
    /// `plug`.
    Plug = 9,
    /// `unplug`.
    Unplug = 10,
    /// `sensor`: a sensor's setting, its id the command's name (decimal), its value `steps`' bits.
    Sensor = 11,
}

/// The verdict. Its values are fixed: the `scenario` section saves them.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
#[repr(u32)]
pub enum ScnStatus {
    /// Still running.
    #[default]
    Running = 0,
    /// Passed.
    Pass = 1,
    /// Failed.
    Fail = 2,
}

/// One parsed command.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct ScnCmd {
    /// The command.
    pub op: ScnOp,
    /// The checkpoint's or the key's name (`star`/`hash` already `*`/`#`); a plug's accessory, an unplug's connector.
    pub name: String,
    /// A plug's connector, as `into` names it (empty: the one the board's connectors give the accessory).
    pub connector: String,
    /// The region: x, y, w, h (w = 0: the whole view).
    pub region: [u16; 4],
    /// The still rectangle (w = 0: the whole view).
    pub still: [u16; 4],
    /// Expected hashes.
    pub expect: Vec<u64>,
    /// `settle=`.
    pub settle: u64,
    /// `timeout=`.
    pub timeout: u64,
    /// `hold=`.
    pub hold: u64,
    /// `gap=`.
    pub gap: u64,
    /// `wait`'s steps.
    pub steps: u64,
    /// `new`.
    pub is_new: bool,
    /// The name's n-th use by this op (the shot's `~n`).
    pub occ: u16,
    /// The line.
    pub line: u32,
}

/// What the engine may do to the machine. Lines the machine prints meanwhile (a plug's `CHARGER` line, a screenshot's
/// failure) go onto `out` in order with the engine's own, as on `stdout`.
///
/// The plug methods default to a board with no connectors; a runner whose board has them overrides them.
pub trait ScenarioIo {
    /// The view's pixels, RGB888, `cols × rows × 3` bytes, as the screenshot has them.
    fn render(&mut self, rgb: &mut [u8]);
    /// A key by board name, down or up, with the interactive semantics ([`crate::keys::window_key`]); `false` when the
    /// board has no such key.
    fn key(&mut self, name: &str, down: bool, out: &mut Vec<Diag>) -> bool;
    /// Whether the board has the key (the parse-time check); every name when the runner cannot say.
    fn key_known(&self, name: &str) -> bool {
        let _ = name;
        true
    }
    /// What to write instead of `release NAME` when `name` is a plug's key (the parse-time check), such as
    /// `unplug charger-jack` or `plug sim-card`; `None` for any other key, or when the runner cannot say.
    fn release_word(&self, name: &str) -> Option<String> {
        let _ = name;
        None
    }
    /// The connector a plug of `accessory` goes into: `connector` when given, else the board's one that takes it
    /// (checked at the parse and at the run). `Err` says why there is none, worded to end a refusal.
    ///
    /// # Errors
    /// The board has no such connector, the connector does not take the accessory, or none (or two) of the board's
    /// take it.
    fn plug_into(&self, accessory: &str, connector: Option<&str>) -> Result<String, String> {
        let _ = (accessory, connector);
        Err(String::from("the board has no connectors"))
    }
    /// Whether the board has the connector `connector` (the parse-time check of `unplug`).
    fn connector_known(&self, connector: &str) -> bool {
        let _ = connector;
        false
    }
    /// Puts `accessory` into `connector` (a no-op where it is in already); `false` when the board cannot.
    fn plug(&mut self, connector: &str, accessory: &str, out: &mut Vec<Diag>) -> bool {
        let _ = (connector, accessory, out);
        false
    }
    /// Pulls out whatever is in `connector` (a no-op where it is empty); `false` when the board cannot.
    fn unplug(&mut self, connector: &str, out: &mut Vec<Diag>) -> bool {
        let _ = (connector, out);
        false
    }
    /// A sensor's setting (`sensor ID VALUE`): `false` where no part of the phone takes the id.
    fn sensor(&mut self, id: u16, value: i32, out: &mut Vec<Diag>) -> bool {
        let _ = (id, value, out);
        false
    }
    /// Saves the view as `path` (a checkpoint's screenshot), printing a line only when the file cannot be written.
    fn shot(&mut self, path: &str, out: &mut Vec<Diag>) {
        let _ = (path, out);
    }
    /// Whether the phone is on, when the runner can say; `None` when it cannot, and an `off` then waits for the run
    /// to end.
    fn powered(&self) -> Option<bool> {
        None
    }
}

/// The board a script is checked against before the machine exists ([`Scenario::parse`], [`Scenario::load`]): the
/// keys it may press and the connectors it may plug into, answering the four parse-time questions as a runner's
/// [`ScenarioIo`] does. It presses nothing and shows nothing.
#[derive(Copy, Clone, Debug)]
pub struct Board<'a> {
    /// The board's key set.
    pub pad: &'a Keypad,
    /// The board's connectors (`ngfxe_desc::Board::connectors`): what `plug` and `unplug` name.
    pub connectors: &'a [Connector],
}

impl ScenarioIo for Board<'_> {
    fn render(&mut self, _rgb: &mut [u8]) {}
    fn key(&mut self, _name: &str, _down: bool, _out: &mut Vec<Diag>) -> bool {
        false
    }
    fn key_known(&self, name: &str) -> bool {
        self.pad.key(name).is_some()
    }
    fn release_word(&self, name: &str) -> Option<String> {
        keys::release_word(self.pad, self.connectors, name)
    }
    fn plug_into(&self, accessory: &str, connector: Option<&str>) -> Result<String, String> {
        keys::plug_into(self.connectors, accessory, connector)
    }
    fn connector_known(&self, connector: &str) -> bool {
        ngfxe_desc::connector::find(self.connectors, connector).is_some()
    }
}

/// The picture a script is read against: the view's columns and rows, and where the firmware's frame lies in it (its
/// first column and row in the view, its columns and rows: the panel's `FrameSource::frame_rect`). A script's regions
/// are in the frame's coordinates.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ScnView {
    /// The view's columns.
    pub cols: u16,
    /// The view's rows.
    pub rows: u16,
    /// The frame in the view: x, y, columns, rows.
    pub frame: [u16; 4],
}

impl ScnView {
    /// A view that is the frame.
    #[must_use]
    pub const fn whole(cols: u16, rows: u16) -> ScnView {
        ScnView {
            cols,
            rows,
            frame: [0, 0, cols, rows],
        }
    }
}

/// A rectangle.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
struct Rect {
    x: u16,
    y: u16,
    w: u16,
    h: u16,
}

/// The screen hash of region `r` of a view `cols` pixels wide (`ngfxe_digest::fold::screen_hash`,
/// `docs/formats/hash-folds.md#the-screen-hash`). [`Scenario::parse`] refuses a region outside the view, so the fold
/// always has its rows.
fn region_hash(rgb: &[u8], cols: u16, r: Rect) -> u64 {
    screen_hash(rgb, cols, r.x, r.y, r.w, r.h).unwrap_or(FNV1A64_OFFSET)
}

/// The scripted user.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Scenario {
    cols: u16,
    rows: u16,
    /// The firmware's frame in the view (x, y, columns, rows): where a region's coordinates start.
    frame: [u16; 4],
    shots: String,
    cmd: Vec<ScnCmd>,
    /// The command it is on.
    pub pc: u32,
    /// The verdict so far.
    pub status: ScnStatus,
    /// Why it failed: a 200-byte buffer holding a NUL-terminated string, its stale tail kept.
    why: [u8; 200],
    /// Checkpoints passed.
    pub n_checkpoints: u32,
    started: bool,
    t0: u64,
    key_up_at: u64,
    key_released: bool,
    key_done_at: u64,
    last_event: u64,
    still_hash: u64,
    stable_since: u64,
    have_still: bool,
    prev_rgb: Vec<u8>,
    have_prev_view: bool,
    rgb: Vec<u8>,
    rendered_gen: u64,
    have_frame: bool,
}

/// The C library's `snprintf(buf, sizeof buf, …)` into a fixed buffer: the text up to `cap - 1` bytes, a NUL, the
/// tail after it untouched; nothing into an empty buffer.
fn put_cstr(buf: &mut [u8], s: &str) {
    let Some(max) = buf.len().checked_sub(1) else {
        return;
    };
    let n = s.len().min(max);
    buf[..n].copy_from_slice(&s.as_bytes()[..n]);
    buf[n] = 0;
}

/// The kind of a line the engine printed, by its `SCN ` prefix and word: a checkpoint passed (`SCN ok`), a mark, a key,
/// a checkpoint failed (`SCN FAIL`), the result (`SCN result PASS|FAIL`), another engine line; `None` for any other
/// line (a plug's machine line among them). Frontends sort the lines with this and keep no list of prefixes.
#[must_use]
pub fn kind_of(line: &str) -> Option<ScenarioKind> {
    let rest = line.strip_prefix("SCN ")?;
    Some(if rest.starts_with("ok") {
        ScenarioKind::Checkpoint
    } else if rest.starts_with("mark") {
        ScenarioKind::Mark
    } else if rest.starts_with("key") {
        ScenarioKind::Key
    } else if rest.starts_with("FAIL") {
        ScenarioKind::Fail
    } else if let Some(r) = rest.strip_prefix("result ") {
        ScenarioKind::Result {
            passed: r.starts_with("PASS"),
        }
    } else {
        ScenarioKind::Other
    })
}

/// `s` cut to at most `n` bytes, as `snprintf` into an `n + 1`-byte buffer cuts it, but at a character boundary (a
/// character `snprintf` would split is left out whole). Frontends cut a refusal to [`ERR_CAP`] − 1 with it too.
#[must_use]
pub fn cut(s: &str, n: usize) -> &str {
    if s.len() <= n {
        return s;
    }
    let mut k = n;
    while !s.is_char_boundary(k) {
        k -= 1;
    }
    &s[..k]
}

/// A refusal: `scenario line N: MSG[: TOK]`, cut to the frontend's 300-byte buffer. A token that is not UTF-8 is
/// shown with U+FFFD in place of its raw bytes.
fn errf(line: u32, msg: &str, tok: Option<&[u8]>) -> String {
    let mut s = format!("scenario line {line}: {msg}");
    if let Some(t) = tok {
        s.push_str(": ");
        s.push_str(&String::from_utf8_lossy(t));
    }
    String::from(cut(&s, ERR_CAP - 1))
}

/// A sensor's id: decimal, or hexadecimal after `0x`.
fn parse_sensor_id(s: &[u8]) -> Option<u16> {
    let t = core::str::from_utf8(s).ok()?;
    match t.strip_prefix("0x") {
        Some(h) => u16::from_str_radix(h, 16).ok(),
        None => t.parse().ok(),
    }
}

/// A signed decimal value.
fn parse_signed(s: &[u8]) -> Option<i32> {
    core::str::from_utf8(s).ok()?.parse().ok()
}

/// A step count: the whole token.
fn parse_steps(s: &[u8]) -> Option<u64> {
    let (v, n) = cnum::steps_prefix(s)?;
    (n == s.len()).then_some(v)
}

/// `n` numbers (`strtoul` base 0), comma-separated, nothing after.
fn parse_u16_list(s: &[u8], n: usize) -> Option<[u16; 4]> {
    let mut v = [0u16; 4];
    let mut p = 0;
    for (i, out) in v.iter_mut().enumerate().take(n) {
        let (x, k) = cnum::strtoul(&s[p..], 0);
        if k == 0 || x > 0xFFFF {
            return None;
        }
        *out = x as u16;
        p += k;
        if i + 1 < n {
            if s.get(p) != Some(&b',') {
                return None;
            }
            p += 1;
        }
    }
    (p == s.len()).then_some(v)
}

/// Up to eight hex hashes (`strtoull` base 16), comma-separated (a trailing comma allowed).
fn parse_hashes(s: &[u8]) -> Option<Vec<u64>> {
    let mut out = Vec::new();
    let mut p = 0;
    while p < s.len() {
        if out.len() >= MAX_EXPECT {
            return None;
        }
        let (h, k) = cnum::strtoull(&s[p..], 16);
        if k == 0 {
            return None;
        }
        out.push(h);
        p += k;
        if s.get(p) == Some(&b',') {
            p += 1;
        } else if p < s.len() {
            return None;
        }
    }
    (!out.is_empty()).then_some(out)
}

/// A name's character: the C library's `isalnum` in the "C" locale, or `-`, `_`, `.`.
fn name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-' || c == b'_' || c == b'.'
}

/// The C library's `strtok` over `" \t\r"`.
fn tokens(line: &[u8]) -> Vec<&[u8]> {
    line.split(|c| matches!(c, b' ' | b'\t' | b'\r'))
        .filter(|t| !t.is_empty())
        .collect()
}

impl Scenario {
    /// Parses a script for a view of `cols × rows` that is the frame ([`ScnView::whole`]), as [`Scenario::parse_in`].
    ///
    /// # Errors
    ///
    /// As [`Scenario::parse_in`].
    pub fn parse(text: &[u8], cols: u16, rows: u16, io: &dyn ScenarioIo, shots: &str) -> Result<Scenario, String> {
        Scenario::parse_in(text, ScnView::whole(cols, rows), io, shots)
    }

    /// Parses a script for `view` with `io` checking key names; `shots` is `--scenario-shots` (empty: none). The text
    /// ends at its first NUL, as a C string does.
    ///
    /// # Errors
    ///
    /// The message, naming the line (`scenario line N: …`), exactly as the run prints it after `--scenario FILE: `;
    /// `ErrInval` without a message for a view of zero size, or a frame that is empty or not inside the view.
    pub fn parse_in(text: &[u8], view: ScnView, io: &dyn ScenarioIo, shots: &str) -> Result<Scenario, String> {
        let ScnView { cols, rows, frame } = view;
        let text = &text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())];
        let mut s = Scenario {
            cols,
            rows,
            frame,
            shots: String::from(cut(shots, SHOTS_CAP - 1)),
            cmd: Vec::new(),
            pc: 0,
            status: ScnStatus::Running,
            why: [0; 200],
            n_checkpoints: 0,
            started: false,
            t0: 0,
            key_up_at: 0,
            key_released: false,
            key_done_at: 0,
            last_event: 0,
            still_hash: 0,
            stable_since: 0,
            have_still: false,
            prev_rgb: Vec::new(),
            have_prev_view: false,
            rgb: Vec::new(),
            rendered_gen: 0,
            have_frame: false,
        };
        let [fx, fy, fw, fh] = frame;
        if cols == 0
            || rows == 0
            || fw == 0
            || fh == 0
            || u32::from(fx) + u32::from(fw) > u32::from(cols)
            || u32::from(fy) + u32::from(fh) > u32::from(rows)
        {
            return Err(String::new());
        }
        let mut line = 0u32;
        let mut p = 0usize;
        while p < text.len() {
            line += 1;
            let len = text[p..].iter().position(|&c| c == b'\n').unwrap_or(text.len() - p);
            if len >= 512 {
                return Err(errf(line, "line too long", None));
            }
            let mut buf = &text[p..p + len];
            if let Some(h) = buf.iter().position(|&c| c == b'#') {
                buf = &buf[..h];
            }
            let mut tok = tokens(buf);
            tok.truncate(24);
            if !tok.is_empty() {
                s.parse_cmd(&tok, line, io)?;
            }
            p += len + 1;
        }
        if s.cmd.is_empty() {
            return Err(errf(line, "no commands", None));
        }
        let view = usize::from(cols) * usize::from(rows) * 3;
        s.rgb = vec![0; view];
        s.prev_rgb = vec![0; view];
        Ok(s)
    }

    /// Parses a script file's bytes (at most 65,535, else `PATH: longer than 64 KiB`) for a view that is the frame.
    ///
    /// # Errors
    ///
    /// As [`Scenario::parse`], and the size refusal.
    pub fn load(
        path: &str,
        file: &[u8],
        cols: u16,
        rows: u16,
        io: &dyn ScenarioIo,
        shots: &str,
    ) -> Result<Scenario, String> {
        Scenario::load_in(path, file, ScnView::whole(cols, rows), io, shots)
    }

    /// Parses a script file's bytes (at most 65,535, else `PATH: longer than 64 KiB`) for `view`.
    ///
    /// # Errors
    ///
    /// As [`Scenario::parse_in`], and the size refusal.
    pub fn load_in(
        path: &str,
        file: &[u8],
        view: ScnView,
        io: &dyn ScenarioIo,
        shots: &str,
    ) -> Result<Scenario, String> {
        if file.len() > FILE_MAX {
            return Err(format!("{path}: longer than 64 KiB"));
        }
        Scenario::parse_in(file, view, io, shots)
    }

    fn parse_cmd(&mut self, tok: &[&[u8]], line: u32, io: &dyn ScenarioIo) -> Result<(), String> {
        if self.cmd.len() >= MAX_CMDS {
            return Err(errf(line, "too many commands", None));
        }
        let op_tok = tok[0];
        let mut c = ScnCmd {
            op: ScnOp::End,
            name: String::new(),
            connector: String::new(),
            region: [0; 4],
            still: [0; 4],
            expect: Vec::new(),
            settle: SETTLE_DEFAULT,
            timeout: TIMEOUT_DEFAULT,
            hold: HOLD_DEFAULT,
            gap: HOLD_DEFAULT,
            steps: 0,
            is_new: false,
            occ: 1,
            line,
        };
        let mut first_opt = 1;
        let named = match op_tok {
            b"screen" => Some(ScnOp::Screen),
            b"mark" => Some(ScnOp::Mark),
            b"key" => Some(ScnOp::Key),
            b"press" => Some(ScnOp::Press),
            b"release" => Some(ScnOp::Release),
            b"plug" => Some(ScnOp::Plug),
            b"unplug" => Some(ScnOp::Unplug),
            _ => None,
        };
        if let Some(op) = named {
            if tok.len() < 2 || tok[1].contains(&b'=') {
                return Err(errf(line, "missing name after", Some(op_tok)));
            }
            if tok[1].len() >= NAME_CAP {
                return Err(errf(line, "name too long", Some(tok[1])));
            }
            if !tok[1].iter().all(|&ch| name_char(ch)) {
                return Err(errf(line, "a name is letters, digits, - _ .", Some(tok[1])));
            }
            c.name = String::from_utf8_lossy(tok[1]).into_owned();
            first_opt = 2;
            c.op = op;
            let is_key = matches!(op, ScnOp::Key | ScnOp::Press | ScnOp::Release);
            if is_key && c.name == "star" {
                c.name = String::from("*");
            }
            if is_key && c.name == "hash" {
                c.name = String::from("#");
            }
            if is_key && !io.key_known(&c.name) {
                return Err(errf(line, "the board has no key", Some(c.name.as_bytes())));
            }
            if op == ScnOp::Release
                && let Some(word) = io.release_word(&c.name)
            {
                return Err(errf(
                    line,
                    &format!("a plug is not released (write: {word})"),
                    Some(c.name.as_bytes()),
                ));
            }
            if op == ScnOp::Plug && tok.get(2).copied() == Some(b"into".as_slice()) {
                let Some(at) = tok.get(3).filter(|t| !t.contains(&b'=')) else {
                    return Err(errf(line, "missing connector after", Some(b"into")));
                };
                if at.len() >= NAME_CAP {
                    return Err(errf(line, "name too long", Some(at)));
                }
                if !at.iter().all(|&ch| name_char(ch)) {
                    return Err(errf(line, "a name is letters, digits, - _ .", Some(at)));
                }
                c.connector = String::from_utf8_lossy(at).into_owned();
                first_opt = 4;
            }
            if op == ScnOp::Plug
                && let Err(why) = io.plug_into(&c.name, (!c.connector.is_empty()).then_some(c.connector.as_str()))
            {
                return Err(errf(line, &why, Some(c.name.as_bytes())));
            }
            if op == ScnOp::Unplug && !io.connector_known(&c.name) {
                return Err(errf(line, "the board has no connector", Some(c.name.as_bytes())));
            }
        } else if op_tok == b"sensor" {
            let id = tok.get(1).and_then(|t| parse_sensor_id(t));
            let value = tok.get(2).and_then(|t| parse_signed(t));
            let (Some(id), Some(value)) = (id, value) else {
                return Err(errf(line, "sensor wants an id and a value", tok.get(1).copied()));
            };
            c.op = ScnOp::Sensor;
            c.name = format!("{id}");
            c.steps = i64::from(value) as u64;
            first_opt = 3;
        } else if op_tok == b"wait" {
            let steps = tok.get(1).and_then(|t| parse_steps(t));
            let Some(steps) = steps else {
                return Err(errf(line, "wait wants a step count", tok.get(1).copied()));
            };
            c.steps = steps;
            c.op = ScnOp::Wait;
            first_opt = 2;
        } else if op_tok == b"off" {
            c.op = ScnOp::Off;
        } else if op_tok == b"end" {
            c.op = ScnOp::End;
        } else {
            return Err(errf(line, "unknown command", Some(op_tok)));
        }

        for &t in &tok[first_opt..] {
            if t == b"new" {
                if c.op != ScnOp::Screen {
                    return Err(errf(line, "option does not apply", Some(t)));
                }
                c.is_new = true;
                continue;
            }
            let Some(eq) = t.iter().position(|&ch| ch == b'=') else {
                return Err(errf(line, "expected key=value", Some(t)));
            };
            let (k, v) = (&t[..eq], &t[eq + 1..]);
            let ok = match k {
                b"region" => parse_u16_list(v, 4)
                    .filter(|r| r[2] != 0 && r[3] != 0)
                    .map(|r| c.region = r),
                b"still" => parse_u16_list(v, 4)
                    .filter(|r| r[2] != 0 && r[3] != 0)
                    .map(|r| c.still = r),
                b"expect" => parse_hashes(v).map(|h| c.expect = h),
                b"settle" => parse_steps(v).map(|x| c.settle = x),
                b"timeout" => parse_steps(v).map(|x| c.timeout = x),
                b"hold" => parse_steps(v).filter(|&x| x > 0).map(|x| c.hold = x),
                b"gap" => parse_steps(v).map(|x| c.gap = x),
                _ => None,
            }
            .is_some();
            if !ok {
                return Err(errf(line, "bad option", Some(t)));
            }
            let fits = match k {
                b"hold" => c.op == ScnOp::Key,
                b"gap" => matches!(
                    c.op,
                    ScnOp::Key | ScnOp::Press | ScnOp::Release | ScnOp::Plug | ScnOp::Unplug
                ),
                b"timeout" => matches!(c.op, ScnOp::Screen | ScnOp::Off),
                _ => c.op == ScnOp::Screen || (c.op == ScnOp::Mark && k == b"region"),
            };
            if !fits {
                return Err(errf(line, "option does not apply", Some(t)));
            }
        }
        // a region is in the frame's coordinates, and must fit it
        let [_, _, fw, fh] = self.frame;
        let [x, y, w, h] = c.region;
        if w != 0 && (u32::from(x) + u32::from(w) > u32::from(fw) || u32::from(y) + u32::from(h) > u32::from(fh)) {
            return Err(errf(line, "region outside the view", None));
        }
        let [sx, sy, sw, sh] = c.still;
        if sw != 0 && (u32::from(sx) + u32::from(sw) > u32::from(fw) || u32::from(sy) + u32::from(sh) > u32::from(fh)) {
            return Err(errf(line, "still outside the view", None));
        }
        if matches!(c.op, ScnOp::Screen | ScnOp::Mark) {
            let prior = self.cmd.iter().filter(|p| p.op == c.op && p.name == c.name).count();
            c.occ = (1 + prior) as u16;
        }
        self.cmd.push(c);
        Ok(())
    }

    /// The parsed commands.
    #[must_use]
    pub fn commands(&self) -> &[ScnCmd] {
        &self.cmd
    }

    /// Why it failed, as the result line prints it.
    #[must_use]
    pub fn why(&self) -> &str {
        let n = self.why.iter().position(|&c| c == 0).unwrap_or(self.why.len());
        core::str::from_utf8(&self.why[..n]).unwrap_or("")
    }

    /// Whether it is still running: it bounds the off branch's jump and keeps a switched-off run alive.
    #[must_use]
    pub fn running(&self) -> bool {
        self.status == ScnStatus::Running
    }

    /// The view's rectangle a region names: a region (in the frame's coordinates) offset by the frame's place in the
    /// view; no region, the whole view.
    fn rect_of(&self, r: [u16; 4]) -> Rect {
        if r[2] == 0 {
            Rect {
                x: 0,
                y: 0,
                w: self.cols,
                h: self.rows,
            }
        } else {
            Rect {
                x: self.frame[0] + r[0],
                y: self.frame[1] + r[1],
                w: r[2],
                h: r[3],
            }
        }
    }

    /// A region as the `SCN` lines name it: as the script wrote it; no region, the whole view.
    fn named(&self, r: [u16; 4]) -> [u16; 4] {
        if r[2] == 0 { [0, 0, self.cols, self.rows] } else { r }
    }

    fn current_hash(&mut self, io: &mut dyn ScenarioIo, r: Rect, fb_gen: u64) -> u64 {
        if !self.have_frame || fb_gen != self.rendered_gen {
            io.render(&mut self.rgb);
            self.rendered_gen = fb_gen;
            self.have_frame = true;
        }
        region_hash(&self.rgb, self.cols, r)
    }

    fn remember_view(&mut self) {
        self.prev_rgb.copy_from_slice(&self.rgb);
        self.have_prev_view = true;
    }

    fn shot(&self, io: &mut dyn ScenarioIo, c: usize, suffix: &str, out: &mut Vec<Diag>) {
        if self.shots.is_empty() {
            return;
        }
        let c = &self.cmd[c];
        let occ = if c.occ > 1 {
            format!("~{}", c.occ)
        } else {
            String::new()
        };
        let path = format!("{}/{}{occ}{suffix}.png", self.shots, c.name);
        io.shot(cut(&path, 719), out); // a 720-byte path buffer, with its NUL
    }

    fn next_cmd(&mut self) {
        self.pc += 1;
        self.started = false;
    }

    fn fail(&mut self, out: &mut Vec<Diag>, step: u64, why: &str) {
        self.status = ScnStatus::Fail;
        put_cstr(&mut self.why, why);
        let w = String::from(self.why());
        say(
            out,
            format!("SCN result FAIL step={step} checkpoints={}  {w}", self.n_checkpoints),
        );
    }

    /// Advances the script at step `step` (`fb_gen`: the panel's frame generation), pushing its `SCN` lines onto `out`
    /// (stdout). Anything but [`ScnStatus::Running`] ends the run.
    pub fn poll(&mut self, io: &mut dyn ScenarioIo, step: u64, fb_gen: u64, out: &mut Vec<Diag>) -> ScnStatus {
        while self.status == ScnStatus::Running {
            let pc = self.pc as usize;
            if pc >= self.cmd.len() {
                self.status = ScnStatus::Pass;
                say(
                    out,
                    format!("SCN result PASS step={step} checkpoints={}", self.n_checkpoints),
                );
                break;
            }
            if !self.started {
                self.started = true;
                self.t0 = step;
                self.key_up_at = 0;
                self.key_released = false;
                self.have_still = false;
            }
            let op = self.cmd[pc].op;
            match op {
                ScnOp::Key => {
                    let (name, hold, gap) = (self.cmd[pc].name.clone(), self.cmd[pc].hold, self.cmd[pc].gap);
                    if self.key_up_at == 0 {
                        if !io.key(&name, true, out) {
                            self.fail(out, step, &format!("key {name}: the board has no such key"));
                            break;
                        }
                        self.key_up_at = step.wrapping_add(hold);
                        self.last_event = step;
                        say(out, format!("SCN key    {name} step={step} down"));
                        return self.status;
                    }
                    if !self.key_released {
                        if step < self.key_up_at {
                            return self.status;
                        }
                        let _ = io.key(&name, false, out);
                        self.key_released = true;
                        self.key_done_at = step.wrapping_add(gap);
                        self.last_event = step;
                        say(out, format!("SCN key    {name} step={step} up"));
                    }
                    if step < self.key_done_at {
                        return self.status;
                    }
                    self.next_cmd();
                }
                ScnOp::Press | ScnOp::Release => {
                    if !self.key_released {
                        let (name, gap) = (self.cmd[pc].name.clone(), self.cmd[pc].gap);
                        let down = op == ScnOp::Press;
                        if !io.key(&name, down, out) {
                            self.fail(out, step, &format!("key {name}: the board has no such key"));
                            break;
                        }
                        self.key_released = true;
                        self.key_done_at = step.wrapping_add(gap);
                        self.last_event = step;
                        say(
                            out,
                            format!("SCN key    {name} step={step} {}", if down { "down" } else { "up" }),
                        );
                    }
                    if step < self.key_done_at {
                        return self.status;
                    }
                    self.next_cmd();
                }
                ScnOp::Plug | ScnOp::Unplug => {
                    if !self.key_released {
                        let (name, gap) = (self.cmd[pc].name.clone(), self.cmd[pc].gap);
                        let line = if op == ScnOp::Plug {
                            let given = self.cmd[pc].connector.clone();
                            let into = match io.plug_into(&name, (!given.is_empty()).then_some(given.as_str())) {
                                Ok(c) => c,
                                Err(why) => {
                                    self.fail(out, step, &format!("plug {name}: {why}"));
                                    break;
                                }
                            };
                            if !io.plug(&into, &name, out) {
                                self.fail(out, step, &format!("plug {name}: the board cannot take it"));
                                break;
                            }
                            format!("SCN plug   {name} step={step} into {into}")
                        } else {
                            if !io.unplug(&name, out) {
                                self.fail(out, step, &format!("unplug {name}: the board has no such connector"));
                                break;
                            }
                            format!("SCN unplug {name} step={step}")
                        };
                        self.key_released = true;
                        self.key_done_at = step.wrapping_add(gap);
                        self.last_event = step;
                        say(out, line);
                    }
                    if step < self.key_done_at {
                        return self.status;
                    }
                    self.next_cmd();
                }
                ScnOp::Sensor => {
                    let (name, bits) = (self.cmd[pc].name.clone(), self.cmd[pc].steps);
                    let (id, value) = (name.parse::<u16>().unwrap_or(0), bits as i64 as i32);
                    if !io.sensor(id, value, out) {
                        self.fail(out, step, &format!("sensor {id}: no part of the phone takes it"));
                        break;
                    }
                    self.last_event = step;
                    say(out, format!("SCN sensor {id} {value} step={step}"));
                    self.next_cmd();
                }
                ScnOp::Wait => {
                    if step.wrapping_sub(self.t0) < self.cmd[pc].steps {
                        return self.status;
                    }
                    self.next_cmd();
                }
                ScnOp::Mark => {
                    let r = self.rect_of(self.cmd[pc].region);
                    let h = self.current_hash(io, r, fb_gen);
                    let [x, y, w, hh] = self.named(self.cmd[pc].region);
                    say(
                        out,
                        format!(
                            "SCN mark   {} step={step} hash={h:016X} region={x},{y},{w},{hh}",
                            self.cmd[pc].name
                        ),
                    );
                    self.remember_view();
                    self.shot(io, pc, "", out);
                    self.next_cmd();
                }
                ScnOp::Screen => {
                    let c = self.cmd[pc].clone();
                    let r = self.rect_of(c.region);
                    let h = self.current_hash(io, r, fb_gen);
                    let sr = self.rect_of(c.still);
                    let sh = self.current_hash(io, sr, fb_gen);
                    if !self.have_still || sh != self.still_hash {
                        self.still_hash = sh;
                        self.stable_since = step;
                        self.have_still = true;
                    }
                    let mut from = self.stable_since.max(self.last_event);
                    if from < self.t0 {
                        from = self.t0;
                    }
                    let settled = step.wrapping_sub(from) >= c.settle;
                    let mut matches = c.expect.is_empty() || c.expect.contains(&h);
                    if c.is_new && self.have_prev_view && region_hash(&self.prev_rgb, self.cols, r) == h {
                        matches = false;
                    }
                    let [nx, ny, nw, nh] = self.named(c.region);
                    if settled && matches {
                        self.remember_view();
                        self.n_checkpoints += 1;
                        say(
                            out,
                            format!(
                                "SCN ok     {} step={step} hash={h:016X} region={nx},{ny},{nw},{nh} waited={}",
                                c.name,
                                step.wrapping_sub(self.t0)
                            ),
                        );
                        self.shot(io, pc, "", out);
                        self.next_cmd();
                        continue;
                    }
                    if step.wrapping_sub(self.t0) >= c.timeout {
                        say(
                            out,
                            format!(
                                "SCN FAIL   {} step={step} hash={h:016X} region={nx},{ny},{nw},{nh} {}",
                                c.name,
                                if !c.expect.is_empty() {
                                    "timeout: the screen never settled on an expected hash"
                                } else if c.is_new {
                                    "timeout: the screen never settled on a new view"
                                } else {
                                    "timeout: the screen never settled"
                                }
                            ),
                        );
                        self.shot(io, pc, ".FAIL", out);
                        self.fail(out, step, &format!("checkpoint {} timed out", c.name));
                        break;
                    }
                    return self.status;
                }
                ScnOp::Off => {
                    if io.powered() == Some(false) {
                        self.n_checkpoints += 1;
                        say(out, format!("SCN ok     off step={step}"));
                        self.next_cmd();
                        continue;
                    }
                    if step.wrapping_sub(self.t0) >= self.cmd[pc].timeout {
                        self.fail(out, step, "expected the phone to switch off");
                    }
                    return self.status;
                }
                ScnOp::End => {
                    self.status = ScnStatus::Pass;
                    say(
                        out,
                        format!("SCN result PASS step={step} checkpoints={}", self.n_checkpoints),
                    );
                    break;
                }
            }
        }
        self.status
    }

    /// The run ended at `step` (the budget, a power-off, an abort): settle an expected `off`, fail anything else still
    /// pending, print the result.
    pub fn finish(&mut self, step: u64, powered_off: bool, out: &mut Vec<Diag>) -> ScnStatus {
        if self.status != ScnStatus::Running {
            return self.status;
        }
        let pc = self.pc as usize;
        let n = self.cmd.len();
        if powered_off
            && pc + 1 < n
            && self.cmd[pc].op == ScnOp::Key
            && self.started
            && self.key_up_at != 0
            && self.cmd[pc + 1].op == ScnOp::Off
        {
            self.pc += 1;
        }
        let pc = self.pc as usize;
        if powered_off && pc < n && self.cmd[pc].op == ScnOp::Off {
            self.n_checkpoints += 1;
            say(out, format!("SCN ok     off step={step}"));
            self.pc += 1;
            let pc = self.pc as usize;
            if pc >= n || self.cmd[pc].op == ScnOp::End {
                self.status = ScnStatus::Pass;
                say(
                    out,
                    format!("SCN result PASS step={step} checkpoints={}", self.n_checkpoints),
                );
                return self.status;
            }
            self.fail(out, step, "commands after `off` cannot run: the phone is off");
            return self.status;
        }
        let at = if pc < n {
            format!("line {}", self.cmd[pc].line)
        } else {
            String::from("the end of the script")
        };
        let why = if powered_off {
            format!("the phone switched itself off at {at}")
        } else {
            format!("the run ended at {at} before the script did")
        };
        self.fail(out, step, &why);
        self.status
    }

    /// The restore's line, when a snapshot brought the scenario back: where it resumes, or its verdict.
    #[must_use]
    pub fn restored_line(&self) -> Option<String> {
        if self.status != ScnStatus::Running {
            return Some(format!(
                "restored  the scenario had ended: {}",
                if self.status == ScnStatus::Pass { "PASS" } else { "FAIL" }
            ));
        }
        let pc = self.pc as usize;
        (pc < self.cmd.len()).then(|| {
            format!(
                "restored  the scenario {} command {} of {} (line {})",
                if self.started || self.pc != 0 {
                    "resumes at"
                } else {
                    "starts at"
                },
                self.pc + 1,
                self.cmd.len(),
                self.cmd[pc].line
            )
        })
    }

    /// The script's identity, field by field and little-endian: the `scenario` section's fact.
    #[must_use]
    pub fn script_fnv(&self) -> u64 {
        let le = |h: u64, v: u64, width: usize| fnv1a64(h, &v.to_le_bytes()[..width]);
        let mut h = le(FNV1A64_OFFSET, self.cmd.len() as u64, 4);
        for c in &self.cmd {
            h = le(h, c.op as u64, 1);
            h = fnv1a64(h, c.name.as_bytes());
            h = le(h, 0, 1);
            // only a plug or unplug folds a connector: folding it for every command would change every saved identity
            if matches!(c.op, ScnOp::Plug | ScnOp::Unplug) {
                h = fnv1a64(h, c.connector.as_bytes());
                h = le(h, 0, 1);
            }
            for &k in c.region.iter().chain(&c.still) {
                h = le(h, u64::from(k), 2);
            }
            h = le(h, c.expect.len() as u64, 4);
            for &e in &c.expect {
                h = le(h, e, 8);
            }
            for t in [c.settle, c.timeout, c.hold, c.gap, c.steps] {
                h = le(h, t, 8);
            }
            h = le(h, u64::from(c.is_new), 1);
            h = le(h, u64::from(c.occ), 2);
            h = le(h, u64::from(c.line), 4);
        }
        h
    }
}

impl Visit for Scenario {
    /// The `scenario` section, v1: the script and the view as facts, where the user is, the view it last looked at;
    /// the frame is re-rendered at the next look.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let view = self.rgb.len() as u32;
        v.skip(Skip::Wiring); // io
        v.skip(Skip::Input); // shots
        v.skip(Skip::Input); // cmd
        v.skip(Skip::Input); // n
        v.field("script_fnv(sc)");
        v.same_u64(self.script_fnv(), "the scenario's script");
        v.field("(u32)view");
        v.same_u32(view, "the scenario's view (bytes)");
        v.field("sc->pc");
        v.u32(&mut self.pc);
        let mut status = self.status as u32;
        v.field("sc->status");
        v.enum_bits(&mut status, 4);
        v.field("sc->why");
        v.bytes(&mut self.why);
        v.field("sc->n_checkpoints");
        v.u32(&mut self.n_checkpoints);
        if v.loading() && v.ok() {
            if self.pc as usize > self.cmd.len() {
                v.fail(
                    ResultCode::ErrFormat,
                    format!("the scenario is at command {} of {}", self.pc, self.cmd.len()),
                );
                return;
            }
            self.status = match status {
                0 => ScnStatus::Running,
                1 => ScnStatus::Pass,
                _ => ScnStatus::Fail,
            };
        }
        v.field("sc->started");
        v.bool(&mut self.started);
        v.field("sc->t0");
        v.u64(&mut self.t0);
        v.field("sc->key_up_at");
        v.u64(&mut self.key_up_at);
        v.field("sc->key_released");
        v.bool(&mut self.key_released);
        v.field("sc->key_done_at");
        v.u64(&mut self.key_done_at);
        v.field("sc->last_event");
        v.u64(&mut self.last_event);
        v.field("sc->still_hash");
        v.u64(&mut self.still_hash);
        v.field("sc->stable_since");
        v.u64(&mut self.stable_since);
        v.field("sc->have_still");
        v.bool(&mut self.have_still);
        v.skip(Skip::Wiring); // prev_rgb
        v.field("sc->have_prev_view");
        v.bool(&mut self.have_prev_view);
        if self.have_prev_view {
            v.field("sc->prev_rgb");
            v.bytes(&mut self.prev_rgb);
        }
        v.skip(Skip::Transient); // rgb
        v.skip(Skip::Derived); // rendered_gen
        v.skip(Skip::Derived); // have_frame
        if v.loading() && v.ok() {
            self.have_frame = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each engine line's prefix gives its kind; a machine's line has none.
    #[test]
    fn each_line_says_its_kind() {
        for (line, kind) in [
            (
                "SCN ok     menu step=5 hash=0123456789ABCDEF region=0,0,1,1 waited=3",
                Some(ScenarioKind::Checkpoint),
            ),
            ("SCN ok     off step=9", Some(ScenarioKind::Checkpoint)),
            (
                "SCN mark   idle step=5 hash=0123456789ABCDEF region=0,0,1,1",
                Some(ScenarioKind::Mark),
            ),
            ("SCN key    1 step=5 down", Some(ScenarioKind::Key)),
            (
                "SCN FAIL   menu step=5 hash=0123456789ABCDEF region=0,0,1,1 differs",
                Some(ScenarioKind::Fail),
            ),
            (
                "SCN result PASS step=9 checkpoints=2",
                Some(ScenarioKind::Result { passed: true }),
            ),
            (
                "SCN result FAIL step=9 checkpoints=2  menu",
                Some(ScenarioKind::Result { passed: false }),
            ),
            ("SCN plug   charger step=5 into pop-port", Some(ScenarioKind::Other)),
            ("SCN sensor 1 2 step=5", Some(ScenarioKind::Other)),
            ("CHARGER plugged in", None),
        ] {
            assert_eq!(kind_of(line), kind, "{line}");
        }
    }

    #[test]
    fn a_c_string_is_cut_to_its_buffer_and_ended() {
        let mut buf = [0xAAu8; 5];
        put_cstr(&mut buf, "ab");
        assert_eq!(buf, [b'a', b'b', 0, 0xAA, 0xAA], "the tail untouched");
        put_cstr(&mut buf, "abcdefg");
        assert_eq!(buf, [b'a', b'b', b'c', b'd', 0]);
        put_cstr(&mut [], "abc");
    }
}
