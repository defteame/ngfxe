// SPDX-License-Identifier: MPL-2.0

//! The run-time probes: an MMIO window log (`--mmio-log`), an MMIO histogram (`--mmio-hist`), a companion-register log
//! (`--uem-log`, sharing the window log's line budget), a register watch (`--watch`) and an executed-pc histogram
//! (`--pc-hist`), with their end-of-run tables.
//!
//! Observers only: the MMIO hook gets the value after the device made it and cannot return another ([`BusObserver`]),
//! and the watch reads registers without writing them. A run with every probe armed executes the same instructions as
//! a run with none.
//!
//! # Where the node calls it
//!
//! | Probe | Called |
//! |---|---|
//! | `--mmio-log`, `--mmio-hist` | [`Probes`] in the bus observer's probe slot, MMIO kind only ([`crate::observer`]) |
//! | `--uem-log` | [`Probe::uem_reg`], the UEM's register observer: after its bracket, before the outputs' signal |
//! | `--pc-hist`, `--watch` | [`Probe::pc`], [`Probe::watch_maybe`], [`Probe::watch_hit`] at the step's item 9 |
//! | the tables | [`Probe::report`], the report's last lines, not under `--quiet` |
//!
//! `--watch` and `--pc-hist` run before the instruction while the MCU clock runs. They look at every step, so they turn
//! the plain steps off ([`ProbeConfig::per_step`]).
//!
//! # Row order
//!
//! Rows are placed by count, descending; ties by first touch (`mmio-hist`) or by bucket address (`pc-hist`). The
//! histogram keeps the first [`HIST_CAP`] distinct `(region, offset, direction)` cells; later new cells are dropped and
//! the table says so. The pc table's rows come from a partial selection (`top_buckets`) that pins which rows make the
//! cut on a tie: do not replace it with a sort.
//!
//! # Step counts
//!
//! A line prints the context's step count (`@N`). The bus observer is handed the node's `now`; `now − steps` is
//! constant over a run, so the probe keeps that difference ([`Probes::set_clock`], at the build and after a restore).

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_bus::{BusObserver, Region};
use ngfxe_emu_core::surface::ReportValue;
use ngfxe_emu_core::{AccessCtx, Diag, Effects, Stream};

use crate::coverage::Coverage;
use crate::observer::Lines;

/// `--mmio-log` windows.
pub const MAX_WINDOWS: usize = 8;
/// Cells of the MMIO histogram.
pub const HIST_CAP: usize = 4096;
/// `--watch` pcs.
pub const MAX_WATCH: usize = 64;
/// `--pc-hist` covers pcs below this: PDRAM and all of flash.
pub const PC_HIST_LIMIT: u32 = 0x0200_0000;
/// `--mmio-log-max`'s default.
pub const LOG_MAX: u64 = 4000;
/// `--watch-max`'s default.
pub const WATCH_PRINT: u32 = 8;

/// What the probes watch, from the parsed flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeConfig {
    /// `--mmio-log`: inclusive windows `(lo, hi)`, at most [`MAX_WINDOWS`].
    pub windows: Vec<(u32, u32)>,
    /// `--mmio-log-max`: lines printed by the window log and the register log together.
    pub log_max: u64,
    /// `--uem-log`: the companion registers logged, one bit each (`all`: every bit).
    pub uem_regs: u32,
    /// `--mmio-hist`.
    pub mmio_hist: bool,
    /// `--watch`: pcs, bit 0 cleared, at most [`MAX_WATCH`] (a pc given twice is watched twice).
    pub watch: Vec<u32>,
    /// `--watch-max`: the hits of each pc printed.
    pub watch_max: u32,
    /// `--pc-hist`.
    pub pc_hist: bool,
    /// `--coverage`, `--coverage-out`: the coverage table ([`crate::coverage`]).
    pub coverage: bool,
}

impl Default for ProbeConfig {
    fn default() -> Self {
        ProbeConfig {
            windows: Vec::new(),
            log_max: LOG_MAX,
            uem_regs: 0,
            mmio_hist: false,
            watch: Vec::new(),
            watch_max: WATCH_PRINT,
            pc_hist: false,
            coverage: false,
        }
    }
}

impl ProbeConfig {
    /// Whether any probe is armed.
    #[must_use]
    pub fn armed(&self) -> bool {
        self.wants_mmio() || self.uem_regs != 0 || self.per_step()
    }

    /// Whether the MMIO hook is wanted.
    #[must_use]
    pub fn wants_mmio(&self) -> bool {
        !self.windows.is_empty() || self.mmio_hist || self.coverage
    }

    /// Whether a probe looks at every step (`--pc-hist`, `--watch`): the plain steps are off.
    #[must_use]
    pub fn per_step(&self) -> bool {
        self.pc_hist || !self.watch.is_empty()
    }
}

/// Why a configuration was refused (`ngfxe-args` refuses these first).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum ProbeError {
    /// More than [`MAX_WINDOWS`] windows.
    Windows,
    /// A window whose end lies below its start.
    Window,
    /// More than [`MAX_WATCH`] pcs.
    Watches,
}

impl fmt::Display for ProbeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ProbeError::Windows => "more than 8 --mmio-log windows",
            ProbeError::Window => "an --mmio-log window ends below its start",
            ProbeError::Watches => "more than 64 --watch pcs",
        })
    }
}

impl core::error::Error for ProbeError {}

/// One `(region, offset, direction)` cell of the MMIO histogram, and when it was first touched.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct HistCell {
    /// The region's name.
    pub region: &'static str,
    /// The offset in the region.
    pub off: u32,
    /// A write.
    pub write: bool,
    /// Accesses.
    pub n: u64,
    /// The first access's pc.
    pub first_pc: u32,
    /// The first access's step.
    pub first_step: u64,
    /// The last access's pc.
    pub last_pc: u32,
    /// The last access's value.
    pub last_value: u32,
}

/// The MMIO histogram: cells in first-touch order, and an index over them.
#[derive(Clone, Debug, Default)]
struct Hist {
    cells: Vec<HistCell>,
    index: BTreeMap<(&'static str, u32, bool), u32>,
    /// Accesses whose new cell found the table full.
    dropped: u64,
}

impl Hist {
    /// Counts an access in its cell, created on first access while there is room.
    fn note(&mut self, region: &'static str, off: u32, write: bool, pc: u32, step: u64, value: u32) {
        let k = match self.index.get(&(region, off, write)) {
            Some(&k) => k as usize,
            None => {
                if self.cells.len() >= HIST_CAP {
                    self.dropped += 1;
                    return;
                }
                self.index.insert((region, off, write), self.cells.len() as u32);
                self.cells.push(HistCell {
                    region,
                    off,
                    write,
                    n: 0,
                    first_pc: pc,
                    first_step: step,
                    last_pc: 0,
                    last_value: 0,
                });
                self.cells.len() - 1
            }
        };
        let c = &mut self.cells[k];
        c.n += 1;
        c.last_pc = pc;
        c.last_value = value;
    }
}

/// The executed-pc histogram.
#[derive(Clone, Default)]
struct PcHist {
    /// Counts per 16-byte bucket below [`PC_HIST_LIMIT`].
    buckets: Vec<u32>,
    outside: u64,
    total: u64,
}

impl fmt::Debug for PcHist {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PcHist")
            .field("buckets", &self.buckets.len())
            .field("outside", &self.outside)
            .field("total", &self.total)
            .finish()
    }
}

/// The probes. Their lines go to stdout in order with the machine's other lines, even under `--quiet`.
#[derive(Clone, Debug)]
pub struct Probe {
    windows: Vec<(u32, u32)>,
    log_max: u64,
    n_logged: u64,
    n_log_dropped: u64,
    hist: Option<Hist>,
    coverage: Option<Coverage>,
    watch_pc: Vec<u32>,
    watch_hits: Vec<u64>,
    watch_print: u32,
    /// One bit per `(pc >> 1) & 0xFFFF`.
    watch_bloom: Box<[u8; 8192]>,
    reg_mask: u32,
    pch: Option<PcHist>,
    /// `now − steps`.
    delta: u64,
    /// `--uem-log` lines not yet handed to an `Effects` (the UEM's observer gets the context read-only).
    pending: Vec<Diag>,
}

impl Probe {
    /// The probes `cfg` arms.
    ///
    /// # Errors
    ///
    /// [`ProbeError`] where the options' parse refuses.
    pub fn new(cfg: &ProbeConfig) -> Result<Probe, ProbeError> {
        if cfg.windows.len() > MAX_WINDOWS {
            return Err(ProbeError::Windows);
        }
        if cfg.windows.iter().any(|&(lo, hi)| hi < lo) {
            return Err(ProbeError::Window);
        }
        if cfg.watch.len() > MAX_WATCH {
            return Err(ProbeError::Watches);
        }
        let mut bloom = Box::new([0u8; 8192]);
        let watch_pc: Vec<u32> = cfg.watch.iter().map(|pc| pc & !1).collect();
        for &pc in &watch_pc {
            let h = (pc >> 1) & 0xFFFF;
            bloom[(h >> 3) as usize] |= 1 << (h & 7);
        }
        Ok(Probe {
            windows: cfg.windows.clone(),
            log_max: cfg.log_max,
            n_logged: 0,
            n_log_dropped: 0,
            hist: cfg.mmio_hist.then(Hist::default),
            coverage: cfg.coverage.then(Coverage::default),
            watch_hits: vec![0; watch_pc.len()],
            watch_pc,
            watch_print: cfg.watch_max,
            watch_bloom: bloom,
            reg_mask: cfg.uem_regs,
            pch: cfg.pc_hist.then(|| PcHist {
                buckets: vec![0; (PC_HIST_LIMIT >> 4).max(1) as usize],
                outside: 0,
                total: 0,
            }),
            delta: 0,
            pending: Vec::new(),
        })
    }

    /// Whether the MMIO hook does anything.
    #[inline]
    #[must_use]
    pub fn wants_mmio(&self) -> bool {
        !self.windows.is_empty() || self.hist.is_some() || self.coverage.is_some()
    }

    /// The coverage table, when armed.
    #[must_use]
    pub const fn coverage(&self) -> Option<&Coverage> {
        self.coverage.as_ref()
    }

    /// The coverage table, when armed, to fill at the build.
    pub const fn coverage_mut(&mut self) -> Option<&mut Coverage> {
        self.coverage.as_mut()
    }

    /// Whether a probe looks at every step.
    #[inline]
    #[must_use]
    pub fn per_step(&self) -> bool {
        self.pch.is_some() || !self.watch_pc.is_empty()
    }

    // --- the MMIO hook ------------------------------------------------------------------------------------------

    /// Notes one MMIO access in the coverage table, the histogram, then the first window holding `addr` (a line while
    /// the budget lasts, else a drop).
    #[allow(clippy::too_many_arguments, reason = "the hook: the access and its context")]
    pub fn mmio(
        &mut self,
        out: &mut impl Lines,
        steps: u64,
        ac: &AccessCtx,
        region: &Region,
        addr: u32,
        value: u32,
        size: u8,
        write: bool,
    ) {
        let off = addr.wrapping_sub(region.base);
        if let Some(c) = &mut self.coverage {
            c.access(region, ac, addr, value, write);
        }
        if let Some(h) = &mut self.hist {
            h.note(region.name, off, write, ac.origin.pc, steps, value);
        }
        let Some(_) = self.windows.iter().find(|&&(lo, hi)| addr >= lo && addr <= hi) else {
            return;
        };
        if self.n_logged >= self.log_max {
            self.n_log_dropped += 1;
            return;
        }
        self.n_logged += 1;
        out.line(Diag::Line {
            stream: Stream::Stdout,
            text: mmio_line(region.name, off, value, size, write, ac, steps),
        });
    }

    // --- the companion's registers ---------------------------------------------------------------------------

    /// One CBUS access to the UEM's register file: a line if the register is in the `--uem-log` set and the shared
    /// budget lasts. The line waits for [`Probe::flush`]. A `name` of `None` prints `?`.
    pub fn uem_reg(&mut self, steps: u64, ac: &AccessCtx, reg: u8, name: Option<&str>, value: u32, write: bool) {
        if reg > 31 || self.reg_mask & (1 << reg) == 0 {
            return;
        }
        if self.n_logged >= self.log_max {
            self.n_log_dropped += 1;
            return;
        }
        self.n_logged += 1;
        self.pending.push(Diag::Line {
            stream: Stream::Stdout,
            text: format!(
                "{:<4} {}  0x{reg:02X} {:<12} {} 0x{value:04X}  pc=0x{:08X} lr=0x{:08X} @{steps}",
                "UEM",
                if write { 'W' } else { 'R' },
                name.unwrap_or("?"),
                if write { "<-" } else { "->" },
                ac.origin.pc,
                ac.origin.lr
            ),
        });
    }

    /// Hands the waiting `--uem-log` lines to `out`, in order.
    #[inline]
    pub fn flush(&mut self, out: &mut impl Lines) {
        if !self.pending.is_empty() {
            for d in self.pending.drain(..) {
                out.line(d);
            }
        }
    }

    // --- per step (item 9) ----------------------------------------------------------------------------------

    /// Whether `pc` may be watched (a one-sided test: the watch list decides).
    #[inline]
    #[must_use]
    pub fn watch_maybe(&self, pc: u32) -> bool {
        let h = (pc >> 1) & 0xFFFF;
        !self.watch_pc.is_empty() && self.watch_bloom[(h >> 3) as usize] & (1 << (h & 7)) != 0
    }

    /// Every watch entry on `pc` counts the hit and, for its first `--watch-max`, prints the registers (`regs` with r15
    /// the executing pc; r0–r7, sp, lr and CPSR printed).
    pub fn watch_hit(&mut self, out: &mut impl Lines, pc: u32, step: u64, regs: &[u32; 16], cpsr: u32) {
        for i in 0..self.watch_pc.len() {
            if self.watch_pc[i] != pc {
                continue;
            }
            self.watch_hits[i] += 1;
            let n = self.watch_hits[i];
            if n <= u64::from(self.watch_print) {
                let r = regs;
                out.line(Diag::Line {
                    stream: Stream::Stdout,
                    text: format!(
                        "WATCH 0x{pc:08X} #{n} @{step} r0={:08X} r1={:08X} r2={:08X} r3={:08X} r4={:08X} r5={:08X} \
                         r6={:08X} r7={:08X} sp={:08X} lr={:08X} cpsr={cpsr:08X}",
                        r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[13], r[14]
                    ),
                });
            }
        }
    }

    /// One executed instruction at `pc`, counted in its 16-byte bucket.
    #[inline]
    pub fn pc(&mut self, pc: u32) {
        if let Some(h) = &mut self.pch {
            h.total += 1;
            match h.buckets.get_mut((pc >> 4) as usize) {
                Some(b) => *b = b.wrapping_add(1),
                None => h.outside += 1,
            }
        }
    }

    // --- reading ------------------------------------------------------------------------------------------------

    /// Lines printed by the window and register logs, and dropped past the budget.
    #[must_use]
    pub fn log_counts(&self) -> (u64, u64) {
        (self.n_logged, self.n_log_dropped)
    }

    /// Changes the shared line budget (`--mmio-log-max`), for tests.
    pub fn set_log_max(&mut self, n: u64) {
        self.log_max = n;
    }

    /// The histogram's cells in first-touch order, and the accesses dropped; `None` without `--mmio-hist`.
    #[must_use]
    pub fn hist(&self) -> Option<(&[HistCell], u64)> {
        self.hist.as_ref().map(|h| (h.cells.as_slice(), h.dropped))
    }

    /// The watch entries and their hits, in the order given.
    pub fn watches(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        self.watch_pc.iter().copied().zip(self.watch_hits.iter().copied())
    }

    /// The pc histogram's bucket for `pc`, the samples outside the table and the total; `None` without `--pc-hist`.
    #[must_use]
    pub fn pc_counts(&self, pc: u32) -> Option<(u32, u64, u64)> {
        self.pch.as_ref().map(|h| {
            (
                h.buckets.get((pc >> 4) as usize).copied().unwrap_or(0),
                h.outside,
                h.total,
            )
        })
    }

    // --- the end of the run ---------------------------------------------------------------------------------

    /// The end-of-run tables, at most `top` rows each.
    #[must_use]
    pub fn report(&self, top: u32) -> ProbeReport {
        let mmio_log = (!self.windows.is_empty()).then_some(MmioLogReport {
            lines: self.n_logged,
            dropped: self.n_log_dropped,
        });
        let mmio_hist = self.hist.as_ref().map(|h| {
            let mut rows = h.cells.clone();
            // count descending; the stable sort keeps first-touch order on ties
            rows.sort_by_key(|c| core::cmp::Reverse(c.n));
            let cells = rows.len() as u32;
            rows.truncate(top as usize);
            MmioHistReport {
                cells,
                full: h.dropped != 0,
                rows,
            }
        });
        let watches = self.watches().map(|(pc, hits)| WatchCount { pc, hits }).collect();
        let pc_hist = self.pch.as_ref().filter(|h| h.total != 0).map(|h| PcHistReport {
            total: h.total,
            outside: h.outside,
            rows: top_buckets(&h.buckets, top),
        });
        ProbeReport {
            top,
            mmio_log,
            mmio_hist,
            watches,
            pc_hist,
        }
    }
}

/// The `MMIO` line.
fn mmio_line(name: &str, off: u32, value: u32, size: u8, write: bool, ac: &AccessCtx, steps: u64) -> String {
    let w = usize::from(size) * 2;
    format!(
        "MMIO {}{} {name:<8}+0x{off:03X} {} 0x{value:0w$X}  pc=0x{:08X} lr=0x{:08X} @{steps}",
        if write { 'W' } else { 'R' },
        match size {
            1 => 'b',
            2 => 'h',
            _ => 'w',
        },
        if write { "<-" } else { "->" },
        ac.origin.pc,
        ac.origin.lr
    )
}

/// The busiest `top` pc buckets: once full, a larger count replaces the first minimum. Sorted by count, descending,
/// then address. `top` 0 keeps one row.
fn top_buckets(buckets: &[u32], top: u32) -> Vec<PcBucket> {
    let keep = if top == 0 { 1 } else { top as usize };
    let mut best: Vec<(u32, u32)> = Vec::with_capacity(keep.min(4096));
    for (b, &n) in buckets.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let b = b as u32;
        if best.len() < keep {
            best.push((b, n));
            continue;
        }
        let mut lo = 0;
        for k in 1..best.len() {
            if best[k].1 < best[lo].1 {
                lo = k;
            }
        }
        if n > best[lo].1 {
            best[lo] = (b, n);
        }
    }
    best.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.cmp(&y.0)));
    best.into_iter()
        .map(|(b, n)| PcBucket { base: b << 4, count: n })
        .collect()
}

// --- the report ---------------------------------------------------------------------------------------------------

/// The end-of-run probe tables as data, in field order ([`ProbeReport::lines`], [`ProbeReport::sections`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProbeReport {
    /// `--report-top`: rows per table.
    pub top: u32,
    /// `--mmio-log`'s summary, when a window was given.
    pub mmio_log: Option<MmioLogReport>,
    /// `--mmio-hist`'s table, when armed.
    pub mmio_hist: Option<MmioHistReport>,
    /// `--watch`'s entries, in the order given.
    pub watches: Vec<WatchCount>,
    /// `--pc-hist`'s table, when armed and a step was sampled.
    pub pc_hist: Option<PcHistReport>,
}

/// The window log's summary.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct MmioLogReport {
    /// Lines printed (window and register logs).
    pub lines: u64,
    /// Lines dropped past `--mmio-log-max`.
    pub dropped: u64,
}

/// The MMIO histogram's table.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MmioHistReport {
    /// Distinct cells.
    pub cells: u32,
    /// The table filled and cells were dropped.
    pub full: bool,
    /// The first `top` cells, busiest first.
    pub rows: Vec<HistCell>,
}

/// One watch entry's hits.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct WatchCount {
    /// The pc.
    pub pc: u32,
    /// Times executed.
    pub hits: u64,
}

/// The pc histogram's table.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct PcHistReport {
    /// Steps sampled.
    pub total: u64,
    /// Samples above the table.
    pub outside: u64,
    /// The busiest buckets, busiest first.
    pub rows: Vec<PcBucket>,
}

/// One 16-byte bucket of the pc histogram.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct PcBucket {
    /// Its first address.
    pub base: u32,
    /// Instructions executed in it.
    pub count: u32,
}

impl MmioLogReport {
    /// The line (its unclosed parenthesis included).
    #[must_use]
    pub fn line(&self) -> String {
        format!(
            "mmio-log  {} line(s){}{} dropped past --mmio-log-max",
            self.lines,
            if self.dropped != 0 { ", " } else { " (" },
            self.dropped
        )
    }
}

impl MmioHistReport {
    /// The lines: the header, a row per cell shown, the count of the others.
    #[must_use]
    pub fn lines(&self, top: u32) -> Vec<String> {
        let mut v = Vec::with_capacity(self.rows.len() + 2);
        v.push(format!(
            "mmio-hist {} distinct (block, offset, dir){}",
            self.cells,
            if self.full {
                "  -- TABLE FULL, cells dropped"
            } else {
                ""
            }
        ));
        for c in &self.rows {
            v.push(hist_row(c));
        }
        if self.cells > top {
            v.push(format!("  ... {} more cell(s) not shown", self.cells - top));
        }
        v
    }
}

/// One row of the MMIO histogram.
#[must_use]
pub fn hist_row(c: &HistCell) -> String {
    format!(
        "  {:<8} +0x{:03X} {} n={:<10} first pc=0x{:08X} @{}  last pc=0x{:08X} v=0x{:X}",
        c.region,
        c.off,
        if c.write { 'W' } else { 'R' },
        c.n,
        c.first_pc,
        c.first_step,
        c.last_pc,
        c.last_value
    )
}

impl WatchCount {
    /// The line.
    #[must_use]
    pub fn line(&self) -> String {
        format!("watch     0x{:08X} hits={}", self.pc, self.hits)
    }
}

impl PcHistReport {
    /// The lines: the header, then a row per bucket with its share as `%6.2f` of `100.0 * n / total` (a double,
    /// rounded by [`fixed`]).
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut v = Vec::with_capacity(self.rows.len() + 1);
        v.push(format!(
            "pc-hist   {} step(s) sampled, {} outside the table",
            self.total, self.outside
        ));
        for b in &self.rows {
            let pct = 100.0 * f64::from(b.count) / self.total as f64;
            v.push(format!(
                "  0x{:08X}..0x{:08X}  {:>6}%  {}",
                b.base,
                b.base.wrapping_add(15),
                fixed(pct, 2),
                b.count
            ));
        }
        v
    }
}

impl ProbeReport {
    /// The lines, in order.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut v = Vec::new();
        if let Some(l) = &self.mmio_log {
            v.push(l.line());
        }
        if let Some(h) = &self.mmio_hist {
            v.extend(h.lines(self.top));
        }
        v.extend(self.watches.iter().map(WatchCount::line));
        if let Some(p) = &self.pc_hist {
            v.extend(p.lines());
        }
        v
    }
}

/// `v` as `printf`'s `%.Nf` prints a double (glibc; the Windows C runtime since Windows 10 2004): the exact binary
/// value rounded to `digits` decimals, ties to even, as Rust's `{:.N}` does.
#[must_use]
pub fn fixed(v: f64, digits: usize) -> String {
    format!("{v:.digits$}")
}

// --- the slot -------------------------------------------------------------------------------------------------------

/// The bus observer's probe slot ([`crate::observer::Observer`]'s `P`): the probes when armed, else nothing. An unarmed
/// slot costs one null-pointer test per MMIO access.
#[derive(Clone, Debug, Default)]
pub struct Probes(Option<Box<Probe>>);

impl Probes {
    /// The slot with `cfg`'s probes, or empty when `cfg` arms none.
    ///
    /// # Errors
    ///
    /// [`ProbeError`] where the options' parse refuses.
    pub fn arm(cfg: &ProbeConfig) -> Result<Probes, ProbeError> {
        if !cfg.armed() {
            return Ok(Probes(None));
        }
        Probe::new(cfg).map(|p| Probes(Some(Box::new(p))))
    }

    /// The probes, when armed.
    #[inline]
    #[must_use]
    pub fn get(&self) -> Option<&Probe> {
        self.0.as_deref()
    }

    /// The probes, when armed.
    #[inline]
    pub fn get_mut(&mut self) -> Option<&mut Probe> {
        self.0.as_deref_mut()
    }

    /// Whether a probe looks at every step.
    #[inline]
    #[must_use]
    pub fn per_step(&self) -> bool {
        self.0.as_ref().is_some_and(|p| p.per_step())
    }

    /// Keeps `now − steps` for the lines' step counts.
    pub fn set_clock(&mut self, now: u64, steps: u64) {
        if let Some(p) = self.0.as_deref_mut() {
            p.delta = now.wrapping_sub(steps);
        }
    }

    /// Hands the waiting `--uem-log` lines to `out`.
    #[inline]
    pub fn flush(&mut self, out: &mut impl Lines) {
        if let Some(p) = self.0.as_deref_mut() {
            p.flush(out);
        }
    }

    #[inline]
    fn access(&mut self, fx: &mut Effects, now: u64, ac: &AccessCtx, region: &Region, a: (u32, u32, u8), write: bool) {
        if let Some(p) = self.0.as_deref_mut()
            && p.wants_mmio()
        {
            let steps = now.wrapping_sub(p.delta);
            p.mmio(fx, steps, ac, region, a.0, a.1, a.2, write);
        }
    }
}

impl BusObserver for Probes {
    #[cold]
    #[inline(never)]
    fn undecoded(
        &mut self,
        _: &mut Effects,
        _: u64,
        ac: &AccessCtx,
        at: (ngfxe_emu_core::ViewId, u64),
        addr: u32,
        size: u8,
        is_write: bool,
    ) {
        if let Some(c) = self.0.as_deref_mut().and_then(|p| p.coverage.as_mut()) {
            c.undecoded(ac, at, addr, size, is_write);
        }
    }

    #[inline]
    fn mmio_read(
        &mut self,
        fx: &mut Effects,
        now: u64,
        ac: &AccessCtx,
        region: &Region,
        addr: u32,
        value: u32,
        size: u8,
    ) {
        self.access(fx, now, ac, region, (addr, value, size), false);
    }

    #[inline]
    fn write(&mut self, fx: &mut Effects, now: u64, ac: &AccessCtx, region: &Region, addr: u32, value: u32, size: u8) {
        self.access(fx, now, ac, region, (addr, value, size), true);
    }
}

// --- --watch-pc's report --------------------------------------------------------------------------------------------

/// `--watch-pc`'s end-of-run lines as data.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct WatchPcReport {
    /// The pc watched.
    pub pc: u32,
    /// The step it first executed at and r0–r15 then; `None` if it never ran.
    pub hit: Option<(u64, [u32; 16])>,
}

impl WatchPcReport {
    /// The lines.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        match &self.hit {
            None => alloc::vec![format!("watch     0x{:08X} never executed", self.pc)],
            Some((at, r)) => {
                let mut v = alloc::vec![format!("watch     0x{:08X} first hit @step {at}", self.pc)];
                for k in (0..16).step_by(4) {
                    v.push(format!(
                        "          r{:<2}=0x{:08X} r{:<2}=0x{:08X} r{:<2}=0x{:08X} r{:<2}=0x{:08X}",
                        k,
                        r[k],
                        k + 1,
                        r[k + 1],
                        k + 2,
                        r[k + 2],
                        k + 3,
                        r[k + 3]
                    ));
                }
                v
            }
        }
    }
}

// --- the report's sections -------------------------------------------------------------------------------------------

/// A section of `lines` with its values.
fn section(
    name: &'static str,
    lines: Vec<String>,
    values: Vec<(&str, ReportValue)>,
) -> ngfxe_emu_core::surface::ReportSection {
    ngfxe_emu_core::surface::ReportSection {
        name,
        lines,
        values: values.into_iter().map(|(k, v)| (String::from(k), v)).collect(),
    }
}

impl ProbeReport {
    /// The tables as sections of the node's report: `mmio-log` (with a window), `mmio-hist`, `watch` (a line per
    /// `--watch` entry) and `pc-hist`, in that order; tables the run did not arm are absent.
    #[must_use]
    pub fn sections(&self) -> Vec<ngfxe_emu_core::surface::ReportSection> {
        let mut v = Vec::new();
        if let Some(l) = &self.mmio_log {
            v.push(section(
                "mmio-log",
                alloc::vec![l.line()],
                alloc::vec![
                    ("lines", ReportValue::U64(l.lines)),
                    ("dropped", ReportValue::U64(l.dropped))
                ],
            ));
        }
        if let Some(h) = &self.mmio_hist {
            v.push(section(
                "mmio-hist",
                h.lines(self.top),
                alloc::vec![
                    ("cells", ReportValue::U64(u64::from(h.cells))),
                    ("full", ReportValue::Bool(h.full)),
                    ("shown", ReportValue::U64(h.rows.len() as u64)),
                ],
            ));
        }
        if !self.watches.is_empty() {
            v.push(ngfxe_emu_core::surface::ReportSection {
                name: "watch",
                lines: self.watches.iter().map(WatchCount::line).collect(),
                values: self
                    .watches
                    .iter()
                    .map(|w| (format!("0x{:08X}", w.pc), ReportValue::U64(w.hits)))
                    .collect(),
            });
        }
        if let Some(p) = &self.pc_hist {
            v.push(section(
                "pc-hist",
                p.lines(),
                alloc::vec![
                    ("sampled", ReportValue::U64(p.total)),
                    ("outside", ReportValue::U64(p.outside)),
                    ("shown", ReportValue::U64(p.rows.len() as u64)),
                ],
            ));
        }
        v
    }
}

impl WatchPcReport {
    /// `--watch-pc`'s lines as a section of the node's report (`watch-pc`).
    #[must_use]
    pub fn section(&self) -> ngfxe_emu_core::surface::ReportSection {
        let mut values = alloc::vec![
            ("pc", ReportValue::U64(u64::from(self.pc))),
            ("hit", ReportValue::Bool(self.hit.is_some())),
        ];
        if let Some((at, _)) = self.hit {
            values.push(("step", ReportValue::U64(at)));
        }
        section("watch-pc", self.lines(), values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_rounds_as_printf_does() {
        assert_eq!(fixed(0.25, 1), "0.2", "an exact tie goes to even");
        assert_eq!(fixed(0.75, 1), "0.8");
        assert_eq!(fixed(1.25, 1), "1.2");
        assert_eq!(fixed(0.05, 1), "0.1", "0.05 is a hair above the tie as a double");
        assert_eq!(fixed(21.384_8, 2), "21.38");
        assert_eq!(fixed(100.0, 2), "100.00");
        assert_eq!(format!("{:>6}%", fixed(3.2311, 2)), "  3.23%");
    }

    #[test]
    fn the_selection_keeps_the_recorded_rows_and_orders_them() {
        let mut b = vec![0u32; 16];
        b[1] = 5;
        b[3] = 2;
        b[4] = 2;
        b[7] = 9;
        b[9] = 2;
        let rows = top_buckets(&b, 3);
        let got: Vec<(u32, u32)> = rows.iter().map(|r| (r.base >> 4, r.count)).collect();
        // [1:5, 3:2, 4:2] → 7:9 replaces 3 (the first minimum) → [1:5, 7:9, 4:2]; 9:2 is not larger
        assert_eq!(got, vec![(7, 9), (1, 5), (4, 2)]);
        assert_eq!(top_buckets(&b, 0).len(), 1, "top 0 keeps one row");
    }

    #[test]
    fn the_report_lines_are_the_recorded_ones() {
        let r = ProbeReport {
            top: 1,
            mmio_log: Some(MmioLogReport { lines: 20, dropped: 0 }),
            mmio_hist: Some(MmioHistReport {
                cells: 3,
                full: false,
                rows: vec![HistCell {
                    region: "TIMER",
                    off: 0x112,
                    write: false,
                    n: 15937,
                    first_pc: 0x0134_C1AE,
                    first_step: 105_533,
                    last_pc: 0x0135_125C,
                    last_value: 0x2F,
                }],
            }),
            watches: vec![WatchCount {
                pc: 0x0138_D5A6,
                hits: 3,
            }],
            pc_hist: Some(PcHistReport {
                total: 3_000_000,
                outside: 0,
                rows: vec![PcBucket {
                    base: 0x2510,
                    count: 641_544,
                }],
            }),
        };
        assert_eq!(
            r.lines(),
            vec![
                "mmio-log  20 line(s) (0 dropped past --mmio-log-max",
                "mmio-hist 3 distinct (block, offset, dir)",
                "  TIMER    +0x112 R n=15937      first pc=0x0134C1AE @105533  last pc=0x0135125C v=0x2F",
                "  ... 2 more cell(s) not shown",
                "watch     0x0138D5A6 hits=3",
                "pc-hist   3000000 step(s) sampled, 0 outside the table",
                "  0x00002510..0x0000251F   21.38%  641544",
            ]
        );
        let w = WatchPcReport {
            pc: 0x0100_0240,
            hit: Some((795, core::array::from_fn(|i| i as u32))),
        };
        let l = w.lines();
        assert_eq!(l[0], "watch     0x01000240 first hit @step 795");
        assert_eq!(
            l[1],
            "          r0 =0x00000000 r1 =0x00000001 r2 =0x00000002 r3 =0x00000003"
        );
        assert_eq!(
            l[4],
            "          r12=0x0000000C r13=0x0000000D r14=0x0000000E r15=0x0000000F"
        );
    }

    #[test]
    fn the_sections_carry_the_recorded_lines() {
        let r = ProbeReport {
            top: 40,
            mmio_log: Some(MmioLogReport { lines: 3, dropped: 1 }),
            mmio_hist: None,
            watches: vec![WatchCount { pc: 0x18, hits: 12 }],
            pc_hist: None,
        };
        let s = r.sections();
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].name, "mmio-log");
        assert_eq!(s[0].lines[0], "mmio-log  3 line(s), 1 dropped past --mmio-log-max");
        assert_eq!(s[1].lines[0], "watch     0x00000018 hits=12");
        assert_eq!(s[1].values, [(String::from("0x00000018"), ReportValue::U64(12))]);
        let w = WatchPcReport { pc: 0x18, hit: None }.section();
        assert_eq!(w.lines[0], "watch     0x00000018 never executed");
        assert_eq!(w.name, "watch-pc");
    }
}
