// SPDX-License-Identifier: MPL-2.0

//! The coverage table (`--coverage`, `--coverage-out`): what a run touched that nothing models, block by block and
//! register by register, and what no block decodes.
//!
//! It is an observer in the probes' slot ([`crate::probe::Probe`]): it sees values after they are made, changes none,
//! saves nothing, and is built only when asked for. It is not part of the run's identity; a restored run counts from
//! its restore.
//!
//! The node lists its blocks at the build ([`Block`]). A region no listed block covers is counted under its own name; a
//! window over a store (the flash, a memory bank) is one row, counted whole. Each access lands in one row, classed by
//! the table ([`Class`]). Every not-modelled, reserved or misused row, and every read of a default row, is off the path
//! ([`Summary::off_the_path`]).
//!
//! An access no region decodes reaches [`Coverage::undecoded`]: one row per view, address and width, up to
//! [`UNDECODED_CAP`] rows; later ones are counted and reported. The run's fault policy still applies: `abort` stops at
//! the first, `zero` runs on and lists them all. A row holds no value: carrying one would add to `Bus::write`'s hot
//! path (`--watch` at its first pc shows it).
//!
//! [`Coverage::lines`] is the report. [`Coverage::rows`] is every row, tab-separated and sorted, so two runs compare
//! line by line.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_bus::{RegRow, RegTable, Region, Rung};
use ngfxe_emu_core::{AccessCtx, ViewId};

/// The undecoded rows kept.
pub const UNDECODED_CAP: usize = 4096;

/// A row's class. The variants are ordered worst first, and a row keeps the worst class it saw. A read of a
/// not-modelled, misused or reserved row gets the fault policy's value.
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Class {
    /// No slot at that offset.
    NotModelled,
    /// A write-only register read, or a read-only register written.
    Misused,
    /// A hole the block map declares.
    Reserved,
    /// A register at rung L0: it answers a constant or stores what was written.
    Default,
    /// A block dispatched by hand.
    NoTable,
    /// A register at rung L1 or better.
    Modelled,
    /// A window over a store, counted whole.
    Memory,
}

impl Class {
    /// Its word in the report and the rows.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Class::NotModelled => "not-modelled",
            Class::Misused => "misused",
            Class::Reserved => "reserved",
            Class::Default => "default",
            Class::NoTable => "no-table",
            Class::Modelled => "modelled",
            Class::Memory => "memory",
        }
    }
}

/// A register of a block's table, as coverage reads it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
struct Reg {
    off: u32,
    name: &'static str,
    rung: Rung,
    read: bool,
    write: bool,
}

/// A block as the node lists it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Block {
    name: &'static str,
    base: u32,
    span: u32,
    /// Its registers by offset; `None`: dispatched by hand.
    regs: Option<Vec<Reg>>,
    reserved: Vec<u32>,
}

impl Block {
    /// The block `name` at `base`, `span` bytes, dispatched through `table`.
    #[must_use]
    pub fn of_table<T>(name: &'static str, base: u32, span: u32, table: &RegTable<T>) -> Block {
        Block {
            reserved: table.reserved().collect(),
            ..Block::of_rows(name, base, span, table.rows())
        }
    }

    /// A block whose registers are `rows` (such as two tables composed).
    #[must_use]
    pub fn of_rows(name: &'static str, base: u32, span: u32, rows: impl IntoIterator<Item = RegRow>) -> Block {
        let regs = rows
            .into_iter()
            .map(|r| Reg {
                off: r.off,
                name: r.name,
                rung: r.rung,
                read: r.read,
                write: r.write,
            })
            .collect();
        Block {
            name,
            base,
            span,
            regs: Some(regs),
            reserved: Vec::new(),
        }
    }

    /// A block with no model: every access to it is not modelled.
    #[must_use]
    pub fn unmodelled(name: &'static str, base: u32, span: u32) -> Block {
        Block::of_rows(name, base, span, [])
    }

    /// A block dispatched by hand: its accesses are listed, unclassed.
    #[must_use]
    pub const fn no_table(name: &'static str, base: u32, span: u32) -> Block {
        Block {
            name,
            base,
            span,
            regs: None,
            reserved: Vec::new(),
        }
    }

    /// The block's name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        self.name
    }

    /// The block's first byte.
    #[must_use]
    pub const fn base(&self) -> u32 {
        self.base
    }

    /// How many registers it brings; `None`: dispatched by hand.
    #[must_use]
    pub fn registers(&self) -> Option<usize> {
        self.regs.as_ref().map(Vec::len)
    }

    /// The register an access at `off` reaches, and the row's class for a read or a write.
    fn classify(&self, off: u32, write: bool) -> (Class, Option<&Reg>) {
        let Some(regs) = &self.regs else {
            return (Class::NoTable, None);
        };
        // a register holds its word's offsets: a narrow access at +1 reaches the register at +0 (the table's stride)
        match regs.iter().find(|r| r.off == off & !1) {
            None if self.reserved.contains(&(off & !1)) => (Class::Reserved, None),
            None => (Class::NotModelled, None),
            Some(r) if (write && !r.write) || (!write && !r.read) => (Class::Misused, Some(r)),
            Some(r) if r.rung == Rung::L0 => (Class::Default, Some(r)),
            Some(r) => (Class::Modelled, Some(r)),
        }
    }
}

/// One row of the table: a register or an offset of a block.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Row {
    /// The block's name.
    pub block: &'static str,
    /// The offset in the block.
    pub off: u32,
    /// The register's name, empty where no table names it.
    pub name: &'static str,
    /// The register's rung, 0–3; `None` where no table says.
    pub rung: Option<u8>,
    /// Its worst class seen: the read and the write of one offset may differ (a read-only register written).
    pub class: Class,
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
    /// The pc of its first access.
    pub first_pc: u32,
    /// The value of its first access.
    pub first_value: u32,
}

impl Row {
    /// Whether it is off the path.
    #[must_use]
    pub const fn off_the_path(&self) -> bool {
        match self.class {
            Class::NotModelled | Class::Misused | Class::Reserved => true,
            Class::Default => self.reads != 0,
            Class::NoTable | Class::Modelled | Class::Memory => false,
        }
    }
}

/// One address no region decodes.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Undecoded {
    /// The view.
    pub view: u8,
    /// Its decode limit.
    pub limit: u64,
    /// The address.
    pub addr: u32,
    /// The width in bytes.
    pub size: u8,
    /// Reads.
    pub reads: u64,
    /// Writes.
    pub writes: u64,
    /// The pc of its first access.
    pub first_pc: u32,
    /// The link register of its first access.
    pub first_lr: u32,
}

/// The table's totals.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Summary {
    /// Blocks listed.
    pub blocks: usize,
    /// Blocks touched.
    pub touched: usize,
    /// Rows: registers and offsets touched, memory windows excluded.
    pub rows: usize,
    /// Rows of no slot.
    pub not_modelled: usize,
    /// Rows of a default register read.
    pub defaults_read: usize,
    /// Rows reserved or misused.
    pub misused: usize,
    /// Undecoded rows.
    pub undecoded: usize,
    /// Undecoded accesses past [`UNDECODED_CAP`] rows.
    pub undecoded_dropped: u64,
}

impl Summary {
    /// The rows off the path, which a `Verified` build may not have.
    #[must_use]
    pub const fn off_the_path(&self) -> usize {
        self.not_modelled + self.defaults_read + self.misused + self.undecoded
    }
}

/// The coverage table.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Coverage {
    /// The blocks listed, by base.
    blocks: Vec<Block>,
    /// The rows by (block, offset).
    rows: BTreeMap<(&'static str, u32), Row>,
    /// The undecoded rows by (view, address, width).
    undecoded: BTreeMap<(u8, u32, u8), Undecoded>,
    /// Accesses past the undecoded rows' cap.
    dropped: u64,
}

impl Coverage {
    /// An empty table over `blocks`.
    #[must_use]
    pub fn new(mut blocks: Vec<Block>) -> Coverage {
        blocks.sort_by_key(|b| b.base);
        Coverage {
            blocks,
            ..Coverage::default()
        }
    }

    /// Sets the node's blocks and starts the table afresh.
    pub fn set_blocks(&mut self, blocks: Vec<Block>) {
        *self = Coverage::new(blocks);
    }

    /// The block that holds `addr`.
    fn block(&self, addr: u32) -> Option<&Block> {
        let i = self.blocks.partition_point(|b| b.base <= addr);
        let b = self.blocks.get(i.checked_sub(1)?)?;
        (addr - b.base < b.span).then_some(b)
    }

    /// One device access in `region`. Out of line, to keep the probes' hook small.
    #[inline(never)]
    pub fn access(&mut self, region: &Region, ac: &AccessCtx, addr: u32, value: u32, write: bool) {
        let (block, off, class, name, rung) = match self.block(addr) {
            Some(b) => {
                let off = addr - b.base;
                let (class, reg) = b.classify(off, write);
                let (name, rung) = reg.map_or(("", None), |r| (r.name, Some(r.rung as u8)));
                (b.name, off, class, name, rung)
            }
            None if region.backing.is_some() => (region.name, 0, Class::Memory, "", None),
            None => (region.name, addr.wrapping_sub(region.base), Class::NoTable, "", None),
        };
        let row = self.rows.entry((block, off)).or_insert(Row {
            block,
            off,
            name,
            rung,
            class,
            reads: 0,
            writes: 0,
            first_pc: ac.origin.pc,
            first_value: value,
        });
        row.class = row.class.min(class);
        if write {
            row.writes += 1;
        } else {
            row.reads += 1;
        }
    }

    /// One access that no region of view `view` (decode limit `limit`) decodes.
    pub fn undecoded(&mut self, ac: &AccessCtx, (view, limit): (ViewId, u64), addr: u32, size: u8, is_write: bool) {
        let key = (view.0, addr, size);
        if !self.undecoded.contains_key(&key) && self.undecoded.len() >= UNDECODED_CAP {
            self.dropped += 1;
            return;
        }
        let row = self.undecoded.entry(key).or_insert(Undecoded {
            view: view.0,
            limit,
            addr,
            size,
            reads: 0,
            writes: 0,
            first_pc: ac.origin.pc,
            first_lr: ac.origin.lr,
        });
        if is_write {
            row.writes += 1;
        } else {
            row.reads += 1;
        }
    }

    /// The totals.
    #[must_use]
    pub fn summary(&self) -> Summary {
        let mut s = Summary {
            blocks: self.blocks.len(),
            rows: self.rows.values().filter(|r| r.class != Class::Memory).count(),
            undecoded: self.undecoded.len(),
            undecoded_dropped: self.dropped,
            ..Summary::default()
        };
        s.touched = self
            .blocks
            .iter()
            .filter(|b| self.of_block(b.name).next().is_some())
            .count();
        for r in self.rows.values() {
            match r.class {
                Class::NotModelled => s.not_modelled += 1,
                Class::Misused | Class::Reserved => s.misused += 1,
                Class::Default if r.reads != 0 => s.defaults_read += 1,
                _ => {}
            }
        }
        s
    }

    /// A block's rows, by offset.
    fn of_block<'a>(&'a self, block: &'static str) -> impl Iterator<Item = &'a Row> {
        self.rows.range((block, 0)..=(block, u32::MAX)).map(|(_, r)| r)
    }

    /// The rows, by block and offset.
    pub fn table(&self) -> impl Iterator<Item = &Row> {
        self.rows.values()
    }

    /// The undecoded rows, by view, address and width.
    pub fn undecoded_rows(&self) -> impl Iterator<Item = &Undecoded> {
        self.undecoded.values()
    }

    /// The report: the summary, what is off the path (most-read first), then a row per block.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let s = self.summary();
        let mut out = alloc::vec![
            format!(
                "coverage: {} blocks, {} touched; {} registers touched: {} not modelled, {} defaults read, {} misused or \
                 reserved; {} undecoded",
                s.blocks, s.touched, s.rows, s.not_modelled, s.defaults_read, s.misused, s.undecoded
            ),
            String::from("coverage: not part of the run's identity; counted from the start or the restore"),
        ];
        self.work_lines(s, &mut out);
        self.block_lines(&mut out);
        out
    }

    /// What is off the path: the rows, the worst and the most read first, then the addresses nothing decodes.
    fn work_lines(&self, s: Summary, out: &mut Vec<String>) {
        if s.off_the_path() == 0 {
            out.push(String::from("coverage: empty on the path"));
        } else {
            out.push(String::from("coverage: not on the path yet, most-read first"));
            let mut off: Vec<&Row> = self.rows.values().filter(|r| r.off_the_path()).collect();
            off.sort_by_key(|r| (r.class, core::cmp::Reverse(r.reads), r.block, r.off));
            for r in off {
                // a name that only spells the offset (`PUP+0x34`) says nothing the offset does not
                let at = if r.name.is_empty() || r.name.contains('+') {
                    format!("{} +0x{:X}", r.block, r.off)
                } else {
                    format!("{} {} +0x{:X}", r.block, r.name, r.off)
                };
                out.push(format!(
                    "  {:<13} {at:<32} reads {:<8} writes {:<8} first pc 0x{:08X}",
                    r.class.word(),
                    r.reads,
                    r.writes,
                    r.first_pc
                ));
            }
            let mut un: Vec<&Undecoded> = self.undecoded.values().collect();
            un.sort_by_key(|u| (core::cmp::Reverse(u.reads + u.writes), u.view, u.addr));
            for u in un {
                out.push(format!(
                    "  {:<13} 0x{:08X} {:<21} reads {:<8} writes {:<8} first pc 0x{:08X}  view {}, limit 0x{:X}",
                    "undecoded",
                    u.addr,
                    width(u.size),
                    u.reads,
                    u.writes,
                    u.first_pc,
                    u.view,
                    u.limit
                ));
            }
        }
        if self.dropped != 0 {
            out.push(format!(
                "coverage: {} undecoded accesses past {UNDECODED_CAP} rows, not listed",
                self.dropped
            ));
        }
    }

    /// A row per block, then the regions no block lists, then the memory windows.
    fn block_lines(&self, out: &mut Vec<String>) {
        out.push(String::from("coverage: blocks"));
        out.push(format!(
            "  {:<16} {:<10} {:>5} {:>8} {:>9} {:>8} {:>13} {:>9}",
            "block", "base", "regs", "touched", "modelled", "default", "not modelled", "no table"
        ));
        for b in &self.blocks {
            let count = |c: Class| self.of_block(b.name).filter(|r| r.class == c).count();
            let regs = b.regs.as_ref().map_or(String::from("-"), |r| format!("{}", r.len()));
            out.push(format!(
                "  {:<16} 0x{:08X} {regs:>5} {:>8} {:>9} {:>8} {:>13} {:>9}",
                b.name,
                b.base,
                self.of_block(b.name).count(),
                count(Class::Modelled),
                count(Class::Default),
                count(Class::NotModelled),
                count(Class::NoTable)
            ));
        }
        let listed = |n: &str| self.blocks.iter().any(|b| b.name == n);
        let unlisted = |class: Class| {
            let mut names: Vec<&'static str> = (self.rows.values())
                .filter(|r| r.class == class && !listed(r.block))
                .map(|r| r.block)
                .collect();
            names.dedup();
            names
        };
        for n in unlisted(Class::NoTable) {
            let touched = self.of_block(n).count();
            out.push(format!(
                "  {n:<16} {:<10} {:>5} {touched:>8} {:>9} {:>8} {:>13} {touched:>9}",
                "(a region)", "-", 0, 0, 0
            ));
        }
        let windows = unlisted(Class::Memory);
        if !windows.is_empty() {
            out.push(String::from("coverage: memory windows, counted whole"));
        }
        for n in windows {
            for r in self.of_block(n) {
                out.push(format!("  {n:<16} reads {:<10} writes {}", r.reads, r.writes));
            }
        }
    }

    /// Every row, tab-separated, after a header line: sorted by block and offset, then the undecoded rows by view and
    /// address.
    #[must_use]
    pub fn rows(&self) -> Vec<String> {
        let mut out = alloc::vec![String::from(
            "class\tblock\toffset\tname\trung\treads\twrites\tfirst_pc\tfirst_value"
        )];
        for r in self.rows.values() {
            let rung = r.rung.map_or(String::from("-"), |x| format!("L{x}"));
            out.push(format!(
                "{}\t{}\t0x{:X}\t{}\t{rung}\t{}\t{}\t0x{:08X}\t0x{:08X}",
                r.class.word(),
                r.block,
                r.off,
                r.name,
                r.reads,
                r.writes,
                r.first_pc,
                r.first_value
            ));
        }
        for u in self.undecoded.values() {
            out.push(format!(
                "undecoded\tview {}\t0x{:08X}\t{}\t-\t{}\t{}\t0x{:08X}\t-",
                u.view,
                u.addr,
                width(u.size),
                u.reads,
                u.writes,
                u.first_pc
            ));
        }
        out
    }
}

/// An access's width by name.
const fn width(size: u8) -> &'static str {
    match size {
        1 => "byte",
        2 => "halfword",
        _ => "word",
    }
}
