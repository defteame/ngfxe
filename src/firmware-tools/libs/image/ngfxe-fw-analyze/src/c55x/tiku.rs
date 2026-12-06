// SPDX-License-Identifier: MPL-2.0

//! TIKU's two DSP programs analysed: the program view the loaders leave ([`TikuView`]: each load at its destination,
//! the hand-over's vector page and boot block, the window in place), the descent from the reset target, the loaders'
//! call targets and the vectors, and every byte of each program classed by what claims or reaches it.
//!
//! The classes ([`ByteClass`]), first that applies: the MCU's hand-over (the vector record and the boot block);
//! loaded (a load of the DSP's own loaders reads it out of the window); in place (the descent reaches an instruction
//! in it where no load put it: the A-DSP's code executed from the window); padding (a run of at least
//! [`PAD_RUN`] bytes of `0x00`/`0xFF`); dense (in a 256-byte window above 7 bits a byte, the measure the dense data
//! was first counted with); other (data read in place, tables, code the descent did not reach).
//!
//! Each dense run ([`DenseRun`]) is placed against its neighbours: the last byte before it that something claims or
//! reaches, and the first after; whether any byte of it is claimed or reached; and how uniform its bytes are: the
//! largest chi-square of its byte counts over a full 4 KiB block (255 degrees of freedom: about 255 ± 23 for uniform
//! random bytes, [`UNIFORM_CHI`] the bound taken \[S\]). A run nothing claims, nothing reaches and whose bytes are
//! uniform is fill between the pieces the loaders place; a structured one is data.
//!
//! Compressed audio ([`Stream`]): what nothing claims or reaches is also searched for chains of compressed audio
//! frames ([`crate::audio`]), the one structure high-entropy data shows by itself.

use std::collections::BTreeSet;
use std::fmt;
use std::ops::Range;

use ngfxe_fw_mcu::dsp::vector_record;
use ngfxe_fw_mcu::tiku::dsp::load::Limits;
use ngfxe_fw_mcu::tiku::dsp::{
    self, BOOT_BYTES, Claim, DspError, Handover, Program, Run, Slot, TableSection, VECTOR_BYTES, VECTOR_PAGE,
    WINDOW_BYTES, WINDOW_FLASH, WINDOW_PROGRAM, Walk, WalkError, Window,
};
use ngfxe_isa_c55x::decode::{Unknown, decode};

use super::descent::{Options, Reach, View, descend};
use crate::audio::{Stream, streams};
use crate::stats::{chi_square, entropy, entropy_q32};

/// The shortest run of `0x00`/`0xFF` bytes taken as padding.
pub const PAD_RUN: usize = 16;
/// The window the density is measured in.
pub const WINDOW: usize = 256;
/// The density above which a window is dense, in bits a byte.
pub const DENSE_BITS: u64 = 7;
/// The block a run's uniformity is measured in.
pub const BLOCK: usize = 4096;
/// The largest chi-square (255 degrees of freedom) a uniform block is taken to show \[S: about p = 10⁻⁵ for one block;
/// the bound must hold over every block of every run of a build\].
pub const UNIFORM_CHI: f64 = 360.0;

/// A TIKU DSP's program as its loaders leave it: run-time program addresses to the window's bytes (in the DSP's order)
/// that hold them: each load at its destination (a later load over a destination wins), the hand-over's vector page and
/// boot block at theirs, and the window in place at [`WINDOW_PROGRAM`].
#[derive(Clone, Debug)]
pub struct TikuView<'a> {
    window: &'a Window,
    /// `(first program byte, bytes, first flash byte)`, in the order written.
    stores: Vec<(u32, u32, u32)>,
}

impl<'a> TikuView<'a> {
    /// The view of `window` after `handover` and `walk`'s loads (data-space loads only; I/O loads hold no code).
    #[must_use]
    pub fn new(window: &'a Window, handover: &Handover, walk: &Walk) -> TikuView<'a> {
        let mut stores = vec![
            (VECTOR_PAGE, VECTOR_BYTES, handover.vector_at),
            (handover.boot_dst, BOOT_BYTES, handover.boot_at),
        ];
        for l in walk.loads.iter().filter(|l| !l.io) {
            if let Some(f) = l.flash() {
                stores.push((l.dst_program(), l.bytes(), f));
            }
        }
        TikuView { window, stores }
    }

    /// The store that holds `prog`: its flash byte and the bytes left in it.
    fn locate(&self, prog: u32) -> Option<(u32, u32)> {
        for (dst, len, src) in self.stores.iter().rev() {
            if prog >= *dst && prog - dst < *len {
                return Some((src + (prog - dst), len - (prog - dst)));
            }
        }
        let off = prog.checked_sub(WINDOW_PROGRAM)?;
        (off < WINDOW_BYTES).then(|| (WINDOW_FLASH + off, WINDOW_BYTES - off))
    }
}

impl View for TikuView<'_> {
    fn to_flash(&self, prog: u32) -> Option<u32> {
        self.locate(prog).map(|(f, _)| f)
    }

    fn code(&self, prog: u32) -> Option<&[u8]> {
        let (f, left) = self.locate(prog)?;
        let b = self.window.at_flash(f)?;
        b.get(..(left as usize).min(b.len()))
    }
}

/// A class of program bytes (module docs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ByteClass {
    /// The MCU's hand-over: the vector record and the boot block.
    Handover,
    /// Read out of the window by a load.
    Loaded,
    /// Reached by the descent where no load put it: executed in place.
    InPlace,
    /// A run of `0x00`/`0xFF`.
    Padding,
    /// In a dense window.
    Dense,
    /// Anything else.
    Other,
}

impl ByteClass {
    /// Every class, in order.
    pub const ALL: [ByteClass; 6] = [
        ByteClass::Handover,
        ByteClass::Loaded,
        ByteClass::InPlace,
        ByteClass::Padding,
        ByteClass::Dense,
        ByteClass::Other,
    ];

    /// Its name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            ByteClass::Handover => "handover",
            ByteClass::Loaded => "loaded",
            ByteClass::InPlace => "in-place",
            ByteClass::Padding => "padding",
            ByteClass::Dense => "dense",
            ByteClass::Other => "other",
        }
    }
}

/// A run of dense windows, placed (module docs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DenseRun {
    /// Its first flash byte.
    pub start: u32,
    /// One past its last.
    pub end: u32,
    /// Its 256-byte windows.
    pub windows: u32,
    /// The bytes in it that something claims (the hand-over or a load).
    pub claimed: u32,
    /// The bytes in it the descent reaches.
    pub reached: u32,
    /// The end of the last claimed or reached byte before it (the program's start when none).
    pub after: u32,
    /// The first claimed or reached byte after it (the program's end when none).
    pub before: u32,
    /// Its entropy, in bits a byte, over the whole run.
    pub entropy: f64,
    /// The largest chi-square over its full 4 KiB blocks (`None` when it has none).
    pub chi_max: Option<f64>,
}

impl DenseRun {
    /// Its bytes.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.end - self.start
    }

    /// Whether it is empty.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Whether its bytes look uniform (every full block under [`UNIFORM_CHI`]); a run with no full block is not judged.
    #[must_use]
    pub fn uniform(&self) -> Option<bool> {
        self.chi_max.map(|c| c < UNIFORM_CHI)
    }

    /// Whether nothing claims or reaches any of its bytes.
    #[must_use]
    pub const fn untouched(&self) -> bool {
        self.claimed == 0 && self.reached == 0
    }
}

/// One program analysed.
#[derive(Clone, Debug)]
pub struct ProgramReport {
    /// The program.
    pub program: Program,
    /// What the MCU hands its DSP.
    pub handover: Handover,
    /// Its loaders, walked.
    pub walk: Walk,
    /// The A-DSP's section table with each row's XOR-16 checked (`None` for the C-DSP, or when none reads).
    pub sections: Option<Vec<TableSection>>,
    /// Its bytes by claim.
    pub map: Vec<Run>,
    /// The descent over its view.
    pub reach: Reach,
    /// The seeds the descent started from.
    pub seeds: Vec<u32>,
    /// Its bytes by class, in [`ByteClass::ALL`]'s order.
    pub classes: Vec<(ByteClass, u32)>,
    /// Its dense runs, in flash order.
    pub dense: Vec<DenseRun>,
    /// Its 256-byte windows, and the dense ones among them.
    pub windows: (u32, u32),
    /// The compressed audio streams in what nothing claims or reaches.
    pub streams: Vec<Stream>,
}

impl ProgramReport {
    /// The bytes of one class.
    #[must_use]
    pub fn bytes(&self, class: ByteClass) -> u32 {
        self.classes.iter().find(|(c, _)| *c == class).map_or(0, |(_, n)| *n)
    }

    /// The descent's stops by kind: unassigned heads and codes, stray qualifiers, truncations, listed Lead3 forms.
    #[must_use]
    pub fn stops(&self) -> [(&'static str, usize); 5] {
        let mut n = [
            ("head", 0),
            ("code", 0),
            ("qualifier", 0),
            ("truncated", 0),
            ("listed", 0),
        ];
        for (_, u) in self.reach.stops() {
            let i = match u {
                Unknown::Head(_) => 0,
                Unknown::Code(_) => 1,
                Unknown::StrayQualifier(_) => 2,
                Unknown::Truncated(_) => 3,
                Unknown::Listed(..) => 4,
            };
            if let Some((_, c)) = n.get_mut(i) {
                *c += 1;
            }
        }
        n
    }
}

/// The descent's seeds, each once, ascending: the reset target, every call the walk made, the vectors of the page the
/// program's code set `IVPD` to (each record's 24-bit target), and, for the code the A-DSP runs in place (which its
/// loaded code reaches through function tables the static descent does not follow), every absolute call or branch
/// target (`P24`) in the window that a linear decode of the loaded code names, kept only when the descent from it
/// alone meets no undecodable instruction (a target decoded out of data lands in data, and is dropped).
fn seeds(view: &TikuView<'_>, handover: &Handover, walk: &Walk) -> Vec<u32> {
    let mut s: BTreeSet<u32> = BTreeSet::new();
    s.insert(handover.reset);
    s.extend(walk.calls.iter().copied());
    if let Some(ivpd) = walk.ivp.0 {
        let page = u32::from(ivpd) << 8;
        for k in 0..32u32 {
            // a record of which the view holds the target's bytes, its filler read as 0 where the view ends
            if let Some(r) = view.code(page + 8 * k)
                && r.len() >= 4
            {
                s.insert(vector_record(std::array::from_fn(|i| r.get(i).copied().unwrap_or(0))).target);
            }
        }
    }
    let mut window: BTreeSet<u32> = BTreeSet::new();
    for l in walk.loads.iter().filter(|l| !l.io) {
        let (lo, hi) = (l.dst_program(), l.dst_program() + l.bytes());
        let mut a = lo;
        while a < hi {
            let Some(c) = view.code(a) else { break };
            let i = decode(c);
            if let Some(r) = i.row()
                && r.flow.has_target()
                && r.bits.contains('P')
                && let Some(t) = i.label(a + u32::from(i.len))
                && (WINDOW_PROGRAM..WINDOW_PROGRAM + WINDOW_BYTES).contains(&t)
            {
                window.insert(t);
            }
            a += u32::from(i.len.max(1));
        }
    }
    for t in window {
        if descend(view, &[t], &Options::LEAD3).stops().is_empty() {
            s.insert(t);
        }
    }
    s.into_iter().filter(|a| view.to_flash(*a).is_some()).collect()
}

/// Why a program could not be analysed: its hand-over or its loaders' walk refused, in their own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalyseError {
    /// The hand-over could not be read ([`dsp::handover`]).
    Handover(DspError),
    /// The loaders could not be walked ([`dsp::walk`]).
    Walk(WalkError),
}

impl fmt::Display for AnalyseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AnalyseError::Handover(e) => e.fmt(f),
            AnalyseError::Walk(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for AnalyseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AnalyseError::Handover(e) => Some(e),
            AnalyseError::Walk(e) => Some(e),
        }
    }
}

/// `items` split wherever `key`'s value changes: each run's value and indices, in order.
fn runs<T, K: PartialEq>(items: &[T], key: impl Fn(&T) -> K + Copy) -> impl Iterator<Item = (K, Range<usize>)> {
    let mut at = 0;
    items.chunk_by(move |a, b| key(a) == key(b)).filter_map(move |run| {
        let r = at..at + run.len();
        at = r.end;
        run.first().map(|x| (key(x), r))
    })
}

/// Analyses one program of `window` (module docs), from the hand-over the MCU makes it and its loaders' walk.
#[must_use]
pub fn analyse(window: &Window, program: &Program, handover: Handover, walk: Walk) -> ProgramReport {
    let sections = (program.slot == Slot::Adsp)
        .then(|| dsp::checked_sections(window, program, dsp::ADSP_SECTION_TABLE))
        .flatten();
    let map = dsp::map(program, &handover, &walk);
    let view = TikuView::new(window, &handover, &walk);
    let seeds = seeds(&view, &handover, &walk);
    let reach = descend(&view, &seeds, &Options::LEAD3);
    let covered = reach.covered();
    let (lo, hi) = (program.start, program.end);
    let len = (hi - lo) as usize;
    // the program's bytes in the DSP's order
    let bytes: Vec<u8> = window
        .at_flash(lo)
        .map(|b| b.get(..len.min(b.len())).unwrap_or(b).to_vec())
        .unwrap_or_default();
    // claims by byte
    let mut claim = vec![Claim::Unclaimed; len];
    for r in &map {
        for k in r.start..r.end {
            if let Some(c) = claim.get_mut((k - lo) as usize) {
                *c = r.claim;
            }
        }
    }
    let reached: Vec<bool> = (lo..hi).map(|a| covered.contains(&a)).collect();
    // padding: runs of 0x00/0xFF
    let mut pad = vec![false; len];
    for (fill, r) in runs(&bytes, |b| *b == 0x00 || *b == 0xFF) {
        if fill
            && r.len() >= PAD_RUN
            && let Some(p) = pad.get_mut(r)
        {
            p.fill(true);
        }
    }
    // dense windows
    let dense_win: Vec<bool> = bytes
        .chunks(WINDOW)
        .map(|w| entropy_q32(w) > DENSE_BITS << 32)
        .collect();
    let mut counts = [0u32; 6];
    for (k, ((c, r), p)) in claim.iter().zip(&reached).zip(&pad).take(bytes.len()).enumerate() {
        let class = match c {
            Claim::Vector | Claim::BootBlock => ByteClass::Handover,
            Claim::Load { .. } => ByteClass::Loaded,
            Claim::Unclaimed if *r => ByteClass::InPlace,
            Claim::Unclaimed if *p => ByteClass::Padding,
            Claim::Unclaimed if dense_win.get(k / WINDOW) == Some(&true) => ByteClass::Dense,
            Claim::Unclaimed => ByteClass::Other,
        };
        if let Some(n) = counts.get_mut(class as usize) {
            *n += 1;
        }
    }
    let classes = ByteClass::ALL
        .iter()
        .map(|c| (*c, counts.get(*c as usize).copied().unwrap_or(0)))
        .collect();
    // what something claims or the descent reaches, by byte
    let touched: Vec<bool> = claim
        .iter()
        .zip(&reached)
        .take(bytes.len())
        .map(|(c, r)| *c != Claim::Unclaimed || *r)
        .collect();
    // the dense runs, placed
    let mut dense = Vec::new();
    for (_, r) in runs(&dense_win, |d| *d).filter(|(d, _)| *d) {
        let (w, v) = (r.start, r.end);
        let (s, e) = (w * WINDOW, (v * WINDOW).min(bytes.len()));
        let run = bytes.get(s..e).unwrap_or_default();
        let span = touched.get(s..e).unwrap_or_default();
        // placed by its untouched bytes: the last touched byte before the first of them, the first after the last
        let k0 = span.iter().position(|t| !t).map_or(s, |k| s + k);
        let k1 = span.iter().rposition(|t| !t).map_or(e, |k| s + k + 1);
        let after = touched
            .get(..k0)
            .and_then(|t| t.iter().rposition(|x| *x))
            .map_or(0, |k| k + 1);
        let before = touched
            .get(k1..)
            .and_then(|t| t.iter().position(|x| *x))
            .map_or(bytes.len(), |k| k1 + k);
        let chi_max = run
            .chunks_exact(BLOCK)
            .map(chi_square)
            .fold(None, |m: Option<f64>, c| Some(m.map_or(c, |x| x.max(c))));
        let claims = claim.get(s..e).unwrap_or_default();
        let reaches = reached.get(s..e).unwrap_or_default();
        dense.push(DenseRun {
            start: lo + s as u32,
            end: lo + e as u32,
            windows: (v - w) as u32,
            claimed: claims.iter().filter(|c| **c != Claim::Unclaimed).count() as u32,
            reached: reaches.iter().filter(|r| **r).count() as u32,
            after: lo + after as u32,
            before: lo + before as u32,
            entropy: entropy(run),
            chi_max,
        });
    }
    let windows = (dense_win.len() as u32, dense_win.iter().filter(|d| **d).count() as u32);
    // compressed audio in each untouched span
    let mut found = Vec::new();
    for (_, r) in runs(&touched, |t| *t).filter(|(t, _)| !t) {
        let at = lo + r.start as u32;
        found.extend(streams(bytes.get(r).unwrap_or_default(), at));
    }
    ProgramReport {
        program: *program,
        handover,
        walk,
        sections,
        map,
        reach,
        seeds,
        classes,
        dense,
        windows,
        streams: found,
    }
}

/// Analyses every DSP program of a decrypted TIKU image, lowest first: each its report (its hand-over read and its
/// loaders walked under `limits`), or why not.
#[must_use]
pub fn analyse_image(image: &[u8], limits: &Limits) -> Vec<(Program, Result<ProgramReport, AnalyseError>)> {
    let window = Window::of(image);
    let one = |p: &Program| -> Result<ProgramReport, AnalyseError> {
        let handover = dsp::handover(&window, p).map_err(AnalyseError::Handover)?;
        let walk = dsp::walk(&window, &handover, limits).map_err(AnalyseError::Walk)?;
        Ok(analyse(&window, p, handover, walk))
    };
    dsp::programs(image).into_iter().map(|p| (p, one(&p))).collect()
}
