// SPDX-License-Identifier: MPL-2.0

//! `Shadow`'s comparator: the records the DSP's own code posts to the d2m ring, as the MDI tap reads them, paired in
//! order, class by class, against the records a model fed from the same tap predicts. Chip-neutral: what a class is,
//! which bytes are compared and how far apart in time a pair may lie are an **evidence map** ([`Class`] rows) that the
//! chip's model crate supplies, with a citation and an evidence tag per field (`ngfxe-dsp-hle-mdi::evidence`).
//!
//! **Pairing.** The map puts each record in a class by its [`Key`]. Each class keeps a queue per side, and the two
//! heads pair as soon as both exist.
//!
//! **What is counted, apart:**
//!
//! - a **field mismatch**: a paired record differs in a field whose rule compares it ([`Rule::Equal`], [`Rule::Mask`],
//!   [`Rule::Below`]: the \[C\] fields); each field of each pair counts once, and a pair with any is mismatched;
//! - **out of window**: a pair further apart than the class's [`Tolerance`] (still paired, its fields compared);
//! - **missing**: a predicted record the DSP did not post within the window after its predicted time;
//! - **extra**: a record the DSP posted with no prediction within the window after it, or of no class at all (counted
//!   apart by resource and message id, [`Ident`]);
//! - **pending**: at the end of the run, an unpaired record still inside its window (an open window's forever):
//!   neither missing nor extra yet.
//!
//! [`Rule::Learned`] fields (the map's \[S\] and \[U\] ranges) are never compared: each pair records the model's value
//! and the DSP's ([`Learned`]) for the learned-field table.
//!
//! **Windows are set in the map before any run**, each with its reason: the MCU's own timeout for the class, ±1 TDMA
//! frame for a frame-locked class, [`Tolerance::OPEN`] where the MCU waits as long as it takes. A window widens only
//! with a measurement that says why.
//!
//! **Not state**: the comparator is an instrument. Its findings leave as [`Finding`]s its holder prints, its counts as
//! the end-of-run report ([`Comparator::write_report`]).
//!
//! `no_std` + `alloc`; records are copied when queued (they are few: a few hundred a guest minute).

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use core::fmt::{self, Write};

use ngfxe_bytes::hex::HexUpper;
use ngfxe_mdi::isi;

/// An evidence tag (`CONTRIBUTING.md#evidence-tags`): what a field's value in the model rests on.
pub use ngfxe_emu_core::evidence::Tag;

/// How a field is compared.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Rule {
    /// The bytes are equal; a byte one side has and the other lacks differs.
    Equal,
    /// The bytes are equal under this mask (each byte ANDed with it).
    Mask(u8),
    /// A signed dBm byte: equal when both lie on the same side of this threshold (what the MCU decides from it).
    Below(i8),
    /// Not compared: the model's value is a guess (\[S\], \[U\]); the DSP's is recorded as learned.
    Learned,
}

impl Rule {
    /// Whether a mismatch under this rule counts.
    #[must_use]
    pub const fn compares(self) -> bool {
        !matches!(self, Rule::Learned)
    }
}

/// A field of a class: `len` bytes from record byte `at` (byte 0 the media byte; 0 bytes: to the record's end), in
/// `times` copies `stride` bytes apart (a table of entries; 1 and 0 for one field).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Field {
    /// Its name.
    pub name: &'static str,
    /// Its first byte.
    pub at: u16,
    /// Its bytes; 0: to the record's end.
    pub len: u16,
    /// Its copies.
    pub times: u16,
    /// Between copies.
    pub stride: u16,
    /// How it is compared.
    pub rule: Rule,
    /// What the model's value rests on.
    pub tag: Tag,
    /// Where that is shown.
    pub cite: &'static str,
}

impl Field {
    /// One field of `len` bytes at `at`.
    #[must_use]
    pub const fn one(name: &'static str, at: u16, len: u16, rule: Rule, tag: Tag, cite: &'static str) -> Field {
        Field {
            name,
            at,
            len,
            times: 1,
            stride: 0,
            rule,
            tag,
            cite,
        }
    }

    /// Copy `k`'s bytes of `r`, or none when `r` ends before it.
    fn bytes<'a>(&self, r: &'a [u8], k: u16) -> &'a [u8] {
        let from = usize::from(self.at) + usize::from(k) * usize::from(self.stride);
        if from >= r.len() {
            return &[];
        }
        let to = if self.len == 0 {
            r.len()
        } else {
            (from + usize::from(self.len)).min(r.len())
        };
        &r[from..to]
    }

    /// Whether copy `k` agrees between the predicted record `p` and the actual `a` under the rule.
    fn agrees(&self, p: &[u8], a: &[u8], k: u16) -> bool {
        let (x, y) = (self.bytes(p, k), self.bytes(a, k));
        match self.rule {
            Rule::Learned => true,
            Rule::Equal => x == y,
            Rule::Mask(m) => x.len() == y.len() && x.iter().zip(y).all(|(u, v)| u & m == v & m),
            Rule::Below(t) => match (x.first(), y.first()) {
                (Some(&u), Some(&v)) => (u.cast_signed() < t) == (v.cast_signed() < t),
                (None, None) => true,
                _ => false,
            },
        }
    }
}

/// How far either way from its predicted time the DSP's record may come, with the reason.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Tolerance {
    /// Machine ticks either way; `u64::MAX`: open.
    pub ticks: u64,
    /// As the report prints it (`±4.877 s`, `open`).
    pub label: &'static str,
    /// Why this bound, and where that is shown (its evidence tag is in its definition's doc).
    pub why: &'static str,
}

impl Tolerance {
    /// Open: no MCU timeout is known \[U\], so no record is late; one unpaired at the end is pending.
    pub const OPEN: Tolerance = Tolerance {
        ticks: u64::MAX,
        label: "open",
        why: "no MCU timeout",
    };

    /// Whether `d` ticks apart is inside.
    #[must_use]
    pub const fn holds(&self, d: u64) -> bool {
        d <= self.ticks
    }

    /// The last tick at which a record at `at` may still pair.
    #[must_use]
    pub const fn deadline(&self, at: u64) -> u64 {
        at.saturating_add(self.ticks)
    }
}

/// What puts a record in a class.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Key {
    /// The first record from the DSP after its release or a reset of the d2m ring, whatever its header (the record
    /// that installs the MCU's route to the DSP).
    First,
    /// Message id `msg` on any of `resources`, so a class still pairs where the model guessed the resource wrong (the
    /// DSP's is recorded as learned).
    Msg {
        /// The resources the class's records come on: the model's first, then what the DSP was seen to use.
        resources: &'static [u8],
        /// The message id.
        msg: u8,
    },
    /// Any record on one of `resources`, with any message id or none (a class the MCU takes by its resource alone).
    Resource {
        /// The resources.
        resources: &'static [u8],
    },
}

/// A record's resource and message id — the id `None` when the record is too short to carry one (a length under 4, such
/// as the DSP's two-byte answer to `PN_ALIVE`).
pub type Ident = (u8, Option<u8>);

/// A message class of the evidence map.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Class {
    /// Its name.
    pub name: &'static str,
    /// What puts a record in it.
    pub key: Key,
    /// How far apart a pair may lie.
    pub window: Tolerance,
    /// Its fields, compared or learned; the bytes no field names are neither.
    pub fields: &'static [Field],
    /// Where the class is described.
    pub cite: &'static str,
}

/// A record, with the tick it happened at (the tap's, or the model's predicted one).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Rec {
    /// The machine tick.
    pub at: u64,
    /// The record as it crossed (media byte first).
    pub bytes: Vec<u8>,
}

/// Which side a record came from.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum Side {
    /// The model's prediction.
    Predicted,
    /// What the DSP's own code posted.
    Actual,
}

/// A finding, as it happens.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Finding {
    /// A paired record differs in a compared field (`copy`: which copy of a repeated field).
    Mismatch {
        /// The class (the map's index).
        class: usize,
        /// The field (the class's index).
        field: usize,
        /// Its copy.
        copy: u16,
        /// The predicted tick.
        predicted_at: u64,
        /// The actual tick.
        actual_at: u64,
        /// The model's bytes.
        predicted: Vec<u8>,
        /// The DSP's bytes.
        actual: Vec<u8>,
    },
    /// A pair outside its class's window.
    Window {
        /// The class.
        class: usize,
        /// The predicted tick.
        predicted_at: u64,
        /// The actual tick.
        actual_at: u64,
    },
    /// A predicted record the DSP did not post in time.
    Missing {
        /// The class.
        class: usize,
        /// The predicted tick.
        at: u64,
    },
    /// A record the DSP posted with no prediction in time (`class` `None`: of no class at all).
    Extra {
        /// The class, if the map has one.
        class: Option<usize>,
        /// The actual tick.
        at: u64,
        /// Its resource.
        resource: u8,
        /// Its message id ([`Ident`]).
        msg: Option<u8>,
    },
    /// The model posted a record the map has no class for — a gap in the map, not in the DSP.
    Unmapped {
        /// The predicted tick.
        at: u64,
        /// Its resource.
        resource: u8,
        /// Its message id ([`Ident`]).
        msg: Option<u8>,
    },
}

/// A class's counts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Counts {
    /// Records predicted.
    pub predicted: u64,
    /// Records the DSP posted.
    pub actual: u64,
    /// Pairs made.
    pub paired: u64,
    /// Pairs with a compared field that differs.
    pub mismatched: u64,
    /// Compared fields that differ, over every pair.
    pub field_mismatches: u64,
    /// Pairs outside the window.
    pub out_of_window: u64,
    /// Predicted, not posted in time.
    pub missing: u64,
    /// Posted, not predicted in time.
    pub extra: u64,
    /// Predicted and still inside the window at the end.
    pub pending_predicted: u64,
    /// Posted and still inside the window at the end.
    pub pending_actual: u64,
    /// The pairs' tick differences, actual less predicted: the least and the greatest.
    pub skew: Option<(i64, i64)>,
}

/// What the DSP puts where the model guessed, for one field of one class: the first few distinct values of each side
/// and how many pairs agreed.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Learned {
    /// The class.
    pub class: usize,
    /// The field.
    pub field: usize,
    /// The model's distinct values.
    pub predicted: Vec<Vec<u8>>,
    /// The DSP's distinct values.
    pub actual: Vec<Vec<u8>>,
    /// Pairs whose two values agreed.
    pub agreed: u64,
    /// Pairs whose two values differed.
    pub differed: u64,
}

/// Distinct values a [`Learned`] keeps per side.
pub const LEARNED_VALUES: usize = 4;

/// The comparator over one evidence map.
#[derive(Clone, Debug)]
pub struct Comparator {
    map: &'static [Class],
    /// Per class: the predicted queue, the actual queue.
    q: Vec<[VecDeque<Rec>; 2]>,
    counts: Vec<Counts>,
    /// The next record of each side is [`Key::First`]'s.
    first: [bool; 2],
    /// The records of no class the DSP posted, by resource and message id.
    unknown: BTreeMap<Ident, u64>,
    /// The records of no class the model posted.
    unmapped: BTreeMap<Ident, u64>,
    learned: Vec<Learned>,
    findings: Vec<Finding>,
    /// Where the comparison stands: every record at or before it is in.
    now: u64,
    /// Ring resets seen.
    pub wipes: u64,
    /// Set by [`Comparator::finish`].
    finished: bool,
}

impl Comparator {
    /// A comparator over `map`, both sides expecting their first record.
    #[must_use]
    pub fn new(map: &'static [Class]) -> Comparator {
        Comparator {
            map,
            q: map.iter().map(|_| [VecDeque::new(), VecDeque::new()]).collect(),
            counts: alloc::vec![Counts::default(); map.len()],
            first: [true; 2],
            unknown: BTreeMap::new(),
            unmapped: BTreeMap::new(),
            learned: Vec::new(),
            findings: Vec::new(),
            now: 0,
            wipes: 0,
            finished: false,
        }
    }

    /// The map.
    #[must_use]
    pub const fn map(&self) -> &'static [Class] {
        self.map
    }

    /// A class's counts.
    #[must_use]
    pub fn counts(&self, class: usize) -> Counts {
        self.counts.get(class).copied().unwrap_or_default()
    }

    /// The counts over every class, the DSP's records of no class added to the extras.
    #[must_use]
    pub fn total(&self) -> Counts {
        let mut t = Counts::default();
        for c in &self.counts {
            t.predicted += c.predicted;
            t.actual += c.actual;
            t.paired += c.paired;
            t.mismatched += c.mismatched;
            t.field_mismatches += c.field_mismatches;
            t.out_of_window += c.out_of_window;
            t.missing += c.missing;
            t.extra += c.extra;
            t.pending_predicted += c.pending_predicted;
            t.pending_actual += c.pending_actual;
            t.skew = match (t.skew, c.skew) {
                (Some((a, b)), Some((x, y))) => Some((a.min(x), b.max(y))),
                (s, None) | (None, s) => s,
            };
        }
        let n: u64 = self.unknown.values().sum();
        t.actual += n;
        t.extra += n;
        t
    }

    /// The DSP's records of no class, by resource and message id.
    #[must_use]
    pub const fn unknown(&self) -> &BTreeMap<Ident, u64> {
        &self.unknown
    }

    /// The model's records of no class, by resource and message id.
    #[must_use]
    pub const fn unmapped(&self) -> &BTreeMap<Ident, u64> {
        &self.unmapped
    }

    /// The learned values, per class and field, in the order first seen.
    #[must_use]
    pub fn learned(&self) -> &[Learned] {
        &self.learned
    }

    /// The findings since the last call, in order.
    pub fn take_findings(&mut self) -> Vec<Finding> {
        core::mem::take(&mut self.findings)
    }

    /// Whether the findings wait to be taken.
    #[must_use]
    pub fn has_findings(&self) -> bool {
        !self.findings.is_empty()
    }

    /// The class a record of `side` falls in (consuming the side's first-record mark).
    fn class_of(&mut self, side: Side, bytes: &[u8]) -> Option<usize> {
        let s = side as usize;
        if core::mem::replace(&mut self.first[s], false)
            && let Some(k) = self.map.iter().position(|c| c.key == Key::First)
        {
            return Some(k);
        }
        let (res, msg) = ident(bytes);
        self.map.iter().position(|c| match c.key {
            Key::Msg { resources, msg: m } => msg == Some(m) && resources.contains(&res),
            Key::Resource { resources } => resources.contains(&res),
            Key::First => false,
        })
    }

    /// A record the model predicts, at its predicted tick `at`.
    pub fn predicted(&mut self, at: u64, bytes: &[u8]) {
        self.take(Side::Predicted, at, bytes);
    }

    /// A record the DSP posted, at the tap's tick `at`.
    pub fn actual(&mut self, at: u64, bytes: &[u8]) {
        self.take(Side::Actual, at, bytes);
    }

    fn take(&mut self, side: Side, at: u64, bytes: &[u8]) {
        match self.class_of(side, bytes) {
            Some(k) => {
                let c = &mut self.counts[k];
                match side {
                    Side::Predicted => c.predicted += 1,
                    Side::Actual => c.actual += 1,
                }
                self.q[k][side as usize].push_back(Rec {
                    at,
                    bytes: bytes.to_vec(),
                });
                self.pair(k);
            }
            None => {
                let (res, msg) = ident(bytes);
                match side {
                    Side::Actual => {
                        *self.unknown.entry((res, msg)).or_default() += 1;
                        self.findings.push(Finding::Extra {
                            class: None,
                            at,
                            resource: res,
                            msg,
                        });
                    }
                    Side::Predicted => {
                        *self.unmapped.entry((res, msg)).or_default() += 1;
                        self.findings.push(Finding::Unmapped { at, resource: res, msg });
                    }
                }
            }
        }
    }

    /// Pairs class `k`'s heads while both sides have one.
    fn pair(&mut self, k: usize) {
        loop {
            let [p, a] = &mut self.q[k];
            if p.is_empty() || a.is_empty() {
                return;
            }
            let (Some(p), Some(a)) = (p.pop_front(), a.pop_front()) else {
                return;
            };
            self.compare(k, &p, &a);
        }
    }

    /// One pair of class `k`: the window, then every field.
    fn compare(&mut self, k: usize, p: &Rec, a: &Rec) {
        let class = self.map[k];
        let d = a.at.abs_diff(p.at);
        let skew = if a.at >= p.at {
            i64::try_from(d).unwrap_or(i64::MAX)
        } else {
            i64::try_from(d).map_or(i64::MIN, |x| -x)
        };
        let c = &mut self.counts[k];
        c.paired += 1;
        c.skew = Some(c.skew.map_or((skew, skew), |(lo, hi)| (lo.min(skew), hi.max(skew))));
        if !class.window.holds(d) {
            c.out_of_window += 1;
            self.findings.push(Finding::Window {
                class: k,
                predicted_at: p.at,
                actual_at: a.at,
            });
        }
        let mut any = false;
        for (fi, f) in class.fields.iter().enumerate() {
            for copy in 0..f.times.max(1) {
                if !f.rule.compares() {
                    self.learn(k, fi, f.bytes(&p.bytes, copy), f.bytes(&a.bytes, copy));
                    continue;
                }
                if f.agrees(&p.bytes, &a.bytes, copy) {
                    continue;
                }
                any = true;
                self.counts[k].field_mismatches += 1;
                self.findings.push(Finding::Mismatch {
                    class: k,
                    field: fi,
                    copy,
                    predicted_at: p.at,
                    actual_at: a.at,
                    predicted: f.bytes(&p.bytes, copy).to_vec(),
                    actual: f.bytes(&a.bytes, copy).to_vec(),
                });
            }
        }
        if any {
            self.counts[k].mismatched += 1;
        }
    }

    /// Records a learned field's two values.
    fn learn(&mut self, class: usize, field: usize, p: &[u8], a: &[u8]) {
        let i = match self.learned.iter().position(|l| l.class == class && l.field == field) {
            Some(i) => i,
            None => {
                self.learned.push(Learned {
                    class,
                    field,
                    ..Learned::default()
                });
                self.learned.len() - 1
            }
        };
        let l = &mut self.learned[i];
        if p == a {
            l.agreed += 1;
        } else {
            l.differed += 1;
        }
        for (vals, v) in [(&mut l.predicted, p), (&mut l.actual, a)] {
            if vals.len() < LEARNED_VALUES && !vals.iter().any(|x| x.as_slice() == v) {
                vals.push(v.to_vec());
            }
        }
    }

    /// A reset of the d2m ring (the MCU's `hw_mdi_reset`, or the UPP's reset): each side's next record is the first
    /// after it ([`Key::First`]).
    pub fn wipe(&mut self) {
        self.wipes += 1;
        self.first = [true; 2];
    }

    /// Every record at or before `now` is in: what waited past its window is missing (predicted) or extra (posted).
    pub fn advance(&mut self, now: u64) {
        if now < self.now {
            return;
        }
        self.now = now;
        for k in 0..self.map.len() {
            let w = self.map[k].window;
            for s in [Side::Predicted, Side::Actual] {
                while let Some(r) = self.q[k][s as usize].front() {
                    if w.deadline(r.at) >= now {
                        break;
                    }
                    let Some(r) = self.q[k][s as usize].pop_front() else {
                        break;
                    };
                    let c = &mut self.counts[k];
                    match s {
                        Side::Predicted => {
                            c.missing += 1;
                            self.findings.push(Finding::Missing { class: k, at: r.at });
                        }
                        Side::Actual => {
                            c.extra += 1;
                            let (resource, msg) = ident(&r.bytes);
                            self.findings.push(Finding::Extra {
                                class: Some(k),
                                at: r.at,
                                resource,
                                msg,
                            });
                        }
                    }
                }
            }
        }
    }

    /// The run ends at `now`. `queued` are the model's records decided but not yet due, each with its predicted tick;
    /// they pair as the others do. What stays unpaired inside its window is pending. Runs once.
    pub fn finish(&mut self, now: u64, queued: impl IntoIterator<Item = (u64, Vec<u8>)>) {
        if self.finished {
            return;
        }
        self.advance(now);
        for (at, bytes) in queued {
            self.take(Side::Predicted, at, &bytes);
        }
        for k in 0..self.map.len() {
            let [p, a] = &self.q[k];
            let (np, na) = (p.len() as u64, a.len() as u64);
            let c = &mut self.counts[k];
            c.pending_predicted = np;
            c.pending_actual = na;
        }
        self.finished = true;
    }

    /// A finding as one line, after `SHADOW ` (the session's event prefix): its kind's word, the class, the ticks, the
    /// field and both values.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_finding(&self, f: &mut dyn Write, x: &Finding) -> fmt::Result {
        let name = |k: usize| self.map.get(k).map_or("?", |c| c.name);
        match x {
            Finding::Mismatch {
                class,
                field,
                copy,
                predicted_at,
                actual_at,
                predicted,
                actual,
            } => {
                let fl = self.map.get(*class).and_then(|c| c.fields.get(*field));
                write!(
                    f,
                    "mismatch {} @{actual_at} (predicted @{predicted_at}): {}",
                    name(*class),
                    fl.map_or("?", |f| f.name)
                )?;
                if let Some(fl) = fl
                    && fl.times > 1
                {
                    write!(f, " #{copy}")?;
                }
                f.write_str(": the model's ")?;
                hex(f, predicted)?;
                f.write_str(", the DSP's ")?;
                hex(f, actual)?;
                if let Some(fl) = fl {
                    write!(f, " [{} {}]", fl.tag.letter(), fl.cite)?;
                }
                Ok(())
            }
            Finding::Window {
                class,
                predicted_at,
                actual_at,
            } => {
                let w = self.map.get(*class).map_or(Tolerance::OPEN, |c| c.window);
                write!(
                    f,
                    "window   {} @{actual_at} (predicted @{predicted_at}, {:+} ticks): outside {} ({})",
                    name(*class),
                    i128::from(*actual_at) - i128::from(*predicted_at),
                    w.label,
                    w.why
                )
            }
            Finding::Missing { class, at } => {
                let w = self.map.get(*class).map_or(Tolerance::OPEN, |c| c.window);
                write!(
                    f,
                    "missing  {} predicted @{at}: none posted within {} ({})",
                    name(*class),
                    w.label,
                    w.why
                )
            }
            Finding::Extra {
                class: Some(k),
                at,
                resource,
                msg,
            } => {
                let w = self.map.get(*k).map_or(Tolerance::OPEN, |c| c.window);
                write!(
                    f,
                    "extra    {} {} @{at}: none predicted within {} ({})",
                    name(*k),
                    Id((*resource, *msg)),
                    w.label,
                    w.why
                )
            }
            Finding::Extra {
                class: None,
                at,
                resource,
                msg,
            } => write!(
                f,
                "extra    {} @{at}: the model predicts no such record",
                Id((*resource, *msg))
            ),
            Finding::Unmapped { at, resource, msg } => write!(
                f,
                "unmapped {} @{at}: the model posted a record the evidence map has no class for",
                Id((*resource, *msg))
            ),
        }
    }

    /// The end-of-run report (not state): the totals, a row per class that saw a record, the records of no class,
    /// then what was learned where the model guessed. Every line starts with `prefix`.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_report(&self, f: &mut dyn Write, prefix: &str) -> fmt::Result {
        let t = self.total();
        writeln!(
            f,
            "{prefix}predicted {}, posted {}; paired {} ({} outside the window), {} with a field mismatch ({} field(s)); \
             missing {}, extra {} ({} of no class); pending {} predicted, {} posted; {} ring reset(s)",
            t.predicted,
            t.actual,
            t.paired,
            t.out_of_window,
            t.mismatched,
            t.field_mismatches,
            t.missing,
            t.extra,
            self.unknown.values().sum::<u64>(),
            t.pending_predicted,
            t.pending_actual,
            self.wipes
        )?;
        writeln!(
            f,
            "{prefix}{:<24} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>9}  {:<12} skew (ticks)",
            "class", "pred", "post", "pair", "mism", "win", "miss", "extra", "pend p/a", "window"
        )?;
        for (k, c) in self.counts.iter().enumerate() {
            if c.predicted == 0 && c.actual == 0 {
                continue;
            }
            let cl = &self.map[k];
            write!(
                f,
                "{prefix}{:<24} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>4}/{:<4}  {:<12}",
                cl.name,
                c.predicted,
                c.actual,
                c.paired,
                c.mismatched,
                c.out_of_window,
                c.missing,
                c.extra,
                c.pending_predicted,
                c.pending_actual,
                cl.window.label
            )?;
            match c.skew {
                Some((lo, hi)) if lo == hi => writeln!(f, " {lo:+}")?,
                Some((lo, hi)) => writeln!(f, " {lo:+} .. {hi:+}")?,
                None => writeln!(f, " -")?,
            }
        }
        if !self.unknown.is_empty() {
            write!(f, "{prefix}posted, of no class:")?;
            for (id, n) in &self.unknown {
                write!(f, " {} x{n}", Id(*id))?;
            }
            writeln!(f)?;
        }
        if !self.unmapped.is_empty() {
            write!(f, "{prefix}predicted, of no class (a gap in the map):")?;
            for (id, n) in &self.unmapped {
                write!(f, " {} x{n}", Id(*id))?;
            }
            writeln!(f)?;
        }
        for l in &self.learned {
            let Some(cl) = self.map.get(l.class) else { continue };
            let Some(fl) = cl.fields.get(l.field) else { continue };
            if l.differed == 0 {
                continue;
            }
            write!(
                f,
                "{prefix}learned  {} {} [{}]: the model's",
                cl.name,
                fl.name,
                fl.tag.letter()
            )?;
            values(f, &l.predicted)?;
            f.write_str("; the DSP's")?;
            values(f, &l.actual)?;
            writeln!(f, " ({} pair(s) differ, {} agree)", l.differed, l.agreed)?;
        }
        Ok(())
    }
}

/// A record's [`Ident`].
fn ident(bytes: &[u8]) -> Ident {
    (
        bytes.get(isi::OFF_RESOURCE).copied().unwrap_or(0),
        bytes.get(isi::OFF_MSG_ID).copied(),
    )
}

/// A record's [`Ident`] as the report prints it: `RR/MM`, or `RR/--` with no message id.
struct Id(Ident);

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            (r, Some(m)) => write!(f, "{r:02X}/{m:02X}"),
            (r, None) => write!(f, "{r:02X}/--"),
        }
    }
}

/// Bytes as hex, `-` for none.
fn hex(f: &mut dyn Write, b: &[u8]) -> fmt::Result {
    if b.is_empty() {
        return f.write_str("-");
    }
    write!(f, "{}", HexUpper(b))
}

/// Distinct values, space-separated, cut after 16 bytes each.
fn values(f: &mut dyn Write, v: &[Vec<u8>]) -> fmt::Result {
    for x in v {
        f.write_str(" ")?;
        if x.len() > 16 {
            hex(f, &x[..16])?;
            f.write_str("..")?;
        } else {
            hex(f, x)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec;
    use ngfxe_mdi::isi;
    use ngfxe_mdi::msg::{alive, l1, res};

    const F_ID: Field = Field::one("msg id", 9, 1, Rule::Equal, Tag::C, "test");
    const F_RES: Field = Field::one("resource", 3, 1, Rule::Learned, Tag::S, "test");
    const F_PAYLOAD: Field = Field::one("payload", 10, 2, Rule::Equal, Tag::C, "test");
    const F_GUESS: Field = Field::one("guess", 12, 2, Rule::Learned, Tag::U, "test");
    const F_LEVELS: Field = Field {
        name: "level",
        at: 13,
        len: 1,
        times: 3,
        stride: 2,
        rule: Rule::Below(-104),
        tag: Tag::C,
        cite: "test",
    };
    const W: Tolerance = Tolerance {
        ticks: 100,
        label: "±100",
        why: "a test's",
    };
    static MAP: [Class; 3] = [
        Class {
            name: "first",
            key: Key::First,
            window: W,
            fields: &[Field::one("device", 2, 1, Rule::Equal, Tag::C, "test")],
            cite: "test",
        },
        Class {
            name: "answer",
            key: Key::Msg {
                resources: &[res::GSM_DSP_CS, res::L1_DSP],
                msg: l1::NO_PSW_FOUND,
            },
            window: W,
            fields: &[F_RES, F_ID, F_PAYLOAD, F_GUESS],
            cite: "test",
        },
        Class {
            name: "levels",
            key: Key::Msg {
                resources: &[res::GSM_DSP_CS],
                msg: l1::ALL_RSSI_RESULTS,
            },
            window: Tolerance::OPEN,
            fields: &[F_LEVELS],
            cite: "test",
        },
    ];

    /// A record from the DSP to the MCU.
    fn rec(res: u8, id: u8, payload: &[u8]) -> Vec<u8> {
        let h = isi::Header {
            rdev: 0x00,
            sdev: isi::DEV_DSP,
            res,
            robj: 0x03,
            sobj: 0x01,
            tid: 0x00,
            id,
        };
        isi::record(&h, payload)
    }

    fn lines(c: &mut Comparator) -> Vec<String> {
        c.take_findings()
            .iter()
            .map(|x| {
                let mut s = String::new();
                c.write_finding(&mut s, x).unwrap();
                s
            })
            .collect()
    }

    /// The first records pair whatever their headers; a class's records pair in order across the resources the class
    /// names, the learned resource recorded and not counted.
    #[test]
    fn records_pair_in_order_by_class_and_the_first_by_position() {
        let mut c = Comparator::new(&MAP);
        c.predicted(10, &rec(res::PN_ALIVE, alive::RESP, &[]));
        c.actual(50, &[0x12, 0x00, 0x7C, 0xD0, 0x00, 0x01, 0x04]);
        c.predicted(60, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0x00, 0x01, 0x00, 0x00]));
        c.actual(90, &rec(res::L1_DSP, l1::NO_PSW_FOUND, &[0x00, 0x01]));
        c.advance(1_000);
        assert!(lines(&mut c).is_empty());
        let (f, a) = (c.counts(0), c.counts(1));
        assert_eq!((f.paired, f.mismatched, f.skew), (1, 0, Some((40, 40))));
        assert_eq!((a.paired, a.mismatched, a.missing, a.extra), (1, 0, 0, 0));
        // learned: the resource (F0 against 3C) and the guessed bytes (present against absent)
        let l = c.learned();
        assert_eq!(l.len(), 2);
        assert_eq!(
            (l[0].predicted.clone(), l[0].actual.clone()),
            (vec![vec![res::GSM_DSP_CS]], vec![vec![res::L1_DSP]])
        );
        assert_eq!(
            (l[1].predicted.clone(), l[1].actual.clone()),
            (vec![vec![0x00, 0x00]], vec![vec![]])
        );
    }

    /// The negative controls: a planted \[C\] byte is caught, a planted \[S\] byte is not.
    #[test]
    fn a_planted_c_byte_is_caught_and_a_planted_s_byte_is_ignored() {
        let mut c = Comparator::new(&MAP);
        c.predicted(0, &rec(res::PN_ALIVE, alive::RESP, &[]));
        c.actual(0, &rec(res::PN_ALIVE, alive::RESP, &[]));
        // [C]: the payload's first byte
        c.predicted(100, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0x00, 0x01, 0x00, 0x00]));
        c.actual(110, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0x01, 0x01, 0x00, 0x00]));
        // [S]/[U]: the resource and the guessed bytes
        c.predicted(200, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0x00, 0x01, 0x00, 0x00]));
        c.actual(210, &rec(res::L1_DSP, l1::NO_PSW_FOUND, &[0x00, 0x01, 0x5A, 0xA5]));
        let l = lines(&mut c);
        assert_eq!(l.len(), 1, "{l:?}");
        assert!(l[0].starts_with("mismatch answer @110 (predicted @100): payload: the model's 0001, the DSP's 0101"));
        let a = c.counts(1);
        assert_eq!((a.paired, a.mismatched, a.field_mismatches), (2, 1, 1));
    }

    /// Late on either side: past the window a prediction is missing, a posted record extra; an open window waits for
    /// ever, and what remains at the end is pending, not missing.
    #[test]
    fn windows_decide_missing_and_extra_and_open_windows_leave_records_pending() {
        let mut c = Comparator::new(&MAP);
        c.predicted(0, &rec(0x00, 0x00, &[]));
        c.actual(0, &rec(0x00, 0x00, &[]));
        c.predicted(1_000, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0, 1, 0, 0]));
        c.advance(1_100);
        assert_eq!(c.counts(1).missing, 0, "the deadline itself is inside");
        c.advance(1_101);
        assert_eq!(c.counts(1).missing, 1);
        c.actual(2_000, &rec(res::L1_DSP, l1::NO_PSW_FOUND, &[0, 1]));
        c.advance(2_101);
        assert_eq!(c.counts(1).extra, 1);
        // a pair made outside the window (both queued, then paired at once when the second arrives)
        c.predicted(3_000, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0, 1, 0, 0]));
        c.actual(3_050, &rec(res::L1_DSP, l1::NO_PSW_FOUND, &[0, 1]));
        assert_eq!(c.counts(1).out_of_window, 0);
        // open: no deadline
        c.predicted(4_000, &rec(res::GSM_DSP_CS, l1::ALL_RSSI_RESULTS, &[0; 8]));
        c.advance(u64::MAX - 1);
        assert_eq!((c.counts(2).missing, c.counts(2).extra), (0, 0));
        c.finish(u64::MAX - 1, []);
        assert_eq!((c.counts(2).pending_predicted, c.counts(2).pending_actual), (1, 0));
        let l = lines(&mut c);
        assert!(l[0].starts_with("missing  answer predicted @1000"), "{l:?}");
        assert!(l[1].starts_with("extra    answer 3C/8A @2000"), "{l:?}");
    }

    /// A pair whose actual record comes before the prediction is known is still a pair; one outside the window is
    /// counted as such, its fields compared.
    #[test]
    fn a_pair_outside_its_window_is_counted_apart() {
        let mut c = Comparator::new(&MAP);
        c.predicted(0, &rec(0x00, 0x00, &[]));
        c.actual(0, &rec(0x00, 0x00, &[]));
        c.actual(5_000, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0, 1]));
        // a queued prediction handed over at the end, for a posted record still pending
        c.advance(5_050);
        c.finish(5_050, [(5_020, rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0, 2, 0, 0]))]);
        let a = c.counts(1);
        assert_eq!((a.paired, a.field_mismatches, a.skew), (1, 1, Some((-20, -20))));
        let mut c = Comparator::new(&MAP);
        c.predicted(0, &rec(0x00, 0x00, &[]));
        c.actual(0, &rec(0x00, 0x00, &[]));
        c.predicted(10, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0, 1, 0, 0]));
        c.actual(500, &rec(res::GSM_DSP_CS, l1::NO_PSW_FOUND, &[0, 1, 0, 0]));
        assert_eq!(c.counts(1).out_of_window, 1);
        assert!(lines(&mut c)[0].starts_with("window   answer @500 (predicted @10, +490 ticks): outside ±100"));
    }

    /// A reset of the d2m ring re-synchronises both sides: the next record of each is the first again.
    #[test]
    fn a_wipe_resynchronises_the_first_record() {
        let mut c = Comparator::new(&MAP);
        c.predicted(0, &rec(res::PN_ALIVE, alive::RESP, &[]));
        c.actual(5, &rec(0xD0, 0x00, &[]));
        c.wipe();
        c.predicted(100, &rec(res::PN_ALIVE, alive::RESP, &[]));
        c.actual(120, &rec(0x23, 0x04, &[0; 14]));
        assert_eq!(c.counts(0).paired, 2);
        assert!(c.unknown().is_empty());
        assert_eq!(c.wipes, 1);
    }

    /// A threshold compares which side of it both levels lie on; the records no class names are counted apart.
    #[test]
    fn levels_compare_by_side_of_the_threshold_and_unknown_records_are_extra() {
        let mut c = Comparator::new(&MAP);
        c.predicted(0, &rec(0x00, 0x00, &[]));
        c.actual(0, &rec(0x00, 0x00, &[]));
        // levels at payload bytes 3, 5, 7: -110, -110, -110 against -108, -100 (a candidate), -120
        let l = |a: i8, b: i8, d: i8| [0, 0, 0, a.cast_unsigned(), 0, b.cast_unsigned(), 0, d.cast_unsigned()];
        c.predicted(10, &rec(res::GSM_DSP_CS, l1::ALL_RSSI_RESULTS, &l(-110, -110, -110)));
        c.actual(20, &rec(res::GSM_DSP_CS, l1::ALL_RSSI_RESULTS, &l(-108, -100, -120)));
        let x = lines(&mut c);
        assert_eq!(x.len(), 1, "{x:?}");
        assert!(x[0].contains("level #1: the model's 92, the DSP's 9C"), "{x:?}");
        c.actual(30, &rec(0x23, 0x04, &[]));
        c.predicted(40, &rec(0x77, 0x01, &[]));
        assert_eq!(c.unknown().get(&(0x23, Some(0x04))), Some(&1));
        assert_eq!(c.unmapped().get(&(0x77, Some(0x01))), Some(&1));
        assert_eq!(c.total().extra, 1);
        let mut r = String::new();
        c.write_report(&mut r, "shadow ").unwrap();
        assert!(r.contains("posted, of no class: 23/04 x1"), "{r}");
        assert!(r.contains("predicted, of no class (a gap in the map): 77/01 x1"), "{r}");
    }

    static BY_RESOURCE: [Class; 2] = [
        Class {
            name: "first",
            key: Key::First,
            window: W,
            fields: &[],
            cite: "test",
        },
        Class {
            name: "alive",
            key: Key::Resource {
                resources: &[res::PN_ALIVE],
            },
            window: W,
            fields: &[Field::one("device", 2, 1, Rule::Equal, Tag::C, "test"), F_ID],
            cite: "test",
        },
    ];

    /// A class keyed by its resource takes any record on it — one too short to carry a message id included, its
    /// absent bytes differing from the model's; a short record of no class is kept apart with no message id.
    #[test]
    fn a_resource_class_takes_a_record_with_no_message_id_and_one_of_no_class_is_kept_apart() {
        let mut c = Comparator::new(&BY_RESOURCE);
        c.predicted(0, &rec(0xD0, 0x00, &[]));
        c.actual(0, &rec(0xD0, 0x00, &[]));
        // the model's four-byte answer against the DSP's two-byte one (objects only, no tid nor message id)
        c.predicted(100, &rec(res::PN_ALIVE, alive::RESP, &[]));
        c.actual(90, &[0x12, 0x00, 0x7C, 0xDA, 0x00, 0x02, 0x00, 0x00]);
        let x = lines(&mut c);
        assert_eq!(x.len(), 1, "{x:?}");
        assert!(
            x[0].starts_with("mismatch alive @90 (predicted @100): msg id: the model's 01, the DSP's -"),
            "{x:?}"
        );
        assert_eq!(c.counts(1).paired, 1);
        c.actual(200, &[0x12, 0x00, 0x7C, 0x23, 0x00, 0x02, 0x00, 0x00]);
        assert_eq!(c.unknown().get(&(0x23, None)), Some(&1));
        let x = lines(&mut c);
        assert_eq!(
            x,
            vec![String::from("extra    23/-- @200: the model predicts no such record")]
        );
    }
}
