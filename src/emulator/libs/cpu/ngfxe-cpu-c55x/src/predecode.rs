// SPDX-License-Identifier: MPL-2.0

//! Pre-decode: a cache of decoded bundles keyed by program address, so a bundle the core runs again is not decoded
//! again. Derived state: never saved, rebuilt on demand.
//!
//! A bundle is what one boundary executes: an instruction, and the next one when that is a pair's second
//! ([`Insn::pairs_with_previous`]: the parallel-enable bit \[D\], or an opcode that marks the position, the `0x9E` and
//! `0x9F` `XCC`/`XCCPART`, the delta register's `L3-XCC-9E` and `L3-XCC-9F` \[D\]). The bundle's end is the base of a
//! relative label and the return address \[D\]. A soft-dual packet (heads `0x8A`–`0x8F`, the delta register's
//! `L3-SD-FAMILY`) is one bundle of its two instructions ([`ngfxe_isa_c55x::soft_dual`]), each its row's revision-2
//! encoding, a memory member carrying the dual operand that stands for its operand byte; it pairs with nothing around
//! it.
//!
//! Invalidation: a bundle depends on every byte its decode read, the next instruction's too (its E bit decides the
//! pairing). The cache marks the 256-byte program pages holding such bytes; a write to a marked page drops the bundles
//! it overlaps. The core's own data writes invalidate at once (data word `W` is program bytes `2W`, `2W + 1`:
//! [`crate::bus`]); other masters' and devices' writes (the NOR's program and erase) arrive through
//! [`ngfxe_emu_core::Processor::invalidate_code`]. The page bitmap is hand-written, not a bitset crate: it is
//! panic-free and allocates nothing on the hot path.

use alloc::boxed::Box;
use alloc::vec;

use ngfxe_isa_c55x::copr::Copr;
use ngfxe_isa_c55x::decode::{Form, Insn, MAX_LEN, RowId, Rows, decode, decode_with};
use ngfxe_isa_c55x::field::{self, sext};
use ngfxe_isa_c55x::operand::{MemMode, mem_mode};
use ngfxe_isa_c55x::soft_dual::Member;
use ngfxe_isa_c55x::table::{ROWS, Row, SOFT_DUAL_ROW};

use crate::bus::C55xBus;
use crate::config::PageModel;
use crate::regs::PROG_MASK;
use crate::stop::Stop;
use crate::unit::{Handler, Table};

/// The most fields a row has: nine, the dual MACs' (`m n c u w d b g r`) and the `MACM[R][40]` family's (`m n s d g u
/// w U r`); `tests::every_row_fits_an_op` holds it.
const MAX_FIELDS: usize = 9;

/// A decoded instruction with its operand fields extracted and its semantics resolved.
pub struct Op<B: C55xBus> {
    /// Its address.
    pub pc: u32,
    /// The decoded bytes.
    pub insn: Insn,
    /// Its row.
    pub row: RowId,
    /// The row's field values, the first `nfields`, in [`RowFields`] order; the letters and widths live there once per
    /// row (37 bytes, not 73, so a bundle fits two cache lines).
    values: [u32; MAX_FIELDS],
    /// How many.
    nfields: u8,
    /// The single memory operand ([`Op::mem`]).
    mem: Option<(u8, u32)>,
    /// Its form ([`Op::mem_form`]), resolved at the decode.
    pub(crate) form: Option<MemMode>,
    /// The dual and coefficient fields `m` (`XXXMMM`), `n` (`YYYMMM`) and `c` (`mm`), read at the decode;
    /// [`NO_FIELD`] where the row has none.
    pub(crate) xyc: [u8; 3],
    /// The semantics, if a unit registered them.
    pub(crate) handler: Option<Handler<B>>,
    /// A soft-dual member's dual AR operand ([`Op::dual_code`]); the address engine forms the operand from it
    /// ([`crate::unit::ea`]).
    pub(crate) dual: Option<u8>,
}

impl<B: C55xBus> Op<B> {
    /// Where field `letter` is kept, if the row has it.
    fn slot(&self, letter: u8) -> Option<usize> {
        self.schema()?.slot(letter, self.nfields)
    }

    /// Its row's fields' letters and widths.
    fn schema(&self) -> Option<&'static RowFields> {
        FIELDS.get(usize::from(self.row))
    }

    /// Its size in bytes (opcode, extension, qualifiers).
    #[must_use]
    pub const fn size(&self) -> u32 {
        self.insn.len as u32
    }

    /// Its row.
    #[must_use]
    pub fn row(&self) -> &'static Row {
        &ROWS[usize::from(self.row)]
    }

    /// Field `letter`'s raw value (0 if the row has none).
    #[must_use]
    pub fn f(&self, letter: u8) -> u32 {
        self.slot(letter).map_or(0, |i| self.values[i])
    }

    /// Field `letter` sign-extended from its width.
    #[must_use]
    pub fn fs(&self, letter: u8) -> i32 {
        match (self.slot(letter), self.schema()) {
            (Some(i), Some(f)) => sext(self.values[i], f.widths[i]),
            _ => 0,
        }
    }

    /// Field `letter`'s width in bits (0 if the row has none).
    #[must_use]
    pub fn width(&self, letter: u8) -> u8 {
        match (self.slot(letter), self.schema()) {
            (Some(i), Some(f)) => f.widths[i],
            _ => 0,
        }
    }

    /// Whether the row has field `letter`.
    #[must_use]
    pub fn has(&self, letter: u8) -> bool {
        self.slot(letter).is_some()
    }

    /// The single memory operand's byte (`AAAA AAAI`) and its extension's value, if the row has one.
    #[must_use]
    pub const fn mem(&self) -> Option<(u8, u32)> {
        self.mem
    }

    /// Whether its parallel-enable bit is set.
    #[must_use]
    pub fn e_bit(&self) -> bool {
        self.insn.parallel()
    }

    /// The single memory operand's form as the decode resolved it: the pointer and its modifier's code, or an absolute
    /// or direct mode (`None` without one). The address engine forms the operand from it; a translator reads it too.
    #[must_use]
    pub const fn mem_form(&self) -> Option<MemMode> {
        self.form
    }

    /// A soft-dual member's dual AR operand (`XXXMMM` or `YYYMMM`), standing for its operand byte (the delta register's
    /// `L3-SD-MEM`); `None` for any other instruction.
    #[must_use]
    pub const fn dual_code(&self) -> Option<u8> {
        self.dual
    }

    /// Whether the row has dual operands (`Xmem`, `Ymem`: its field `m`).
    #[must_use]
    pub(crate) const fn has_xy(&self) -> bool {
        self.xyc[0] != NO_FIELD
    }

    /// Whether the row has a coefficient operand (`Cmem`: its field `c`).
    #[must_use]
    pub(crate) const fn has_c(&self) -> bool {
        self.xyc[2] != NO_FIELD
    }
}

/// [`Op::xyc`]'s mark for a field the row does not have (no dual or coefficient field is eight bits wide:
/// `tests::the_dual_fields_fit_a_byte`).
pub(crate) const NO_FIELD: u8 = u8::MAX;

/// The dual and coefficient fields' letters, in [`Op::xyc`]'s order.
const XYC: [u8; 3] = *b"mnc";

/// What one boundary executes, in two cache lines: its first instruction and what the step reads of every bundle. A
/// pair's second instruction and a decode's stop, which few bundles have, are boxed beside it.
pub struct Bundle<B: C55xBus> {
    /// The first (or only) instruction.
    pub a: Op<B>,
    /// The second of a parallel pair, and the soft-dual packet the two are, if they are one.
    second: Option<Box<Second<B>>>,
    /// The stop the decode found, if any ([`Bundle::stop`]).
    stop: Option<Box<(u32, Stop)>>,
    /// The address after the bundle.
    pub next: u32,
    /// The end of the bytes its decode read (the next instruction's too); a write below it drops the bundle. Unmasked:
    /// past 2^24 it stands for bytes from 0, where the read wrapped ([`crate::bus::C55xBus::fetch`]'s 24-bit
    /// addresses).
    pub end: u32,
    /// The master ticks fetching `[pc, next)` keeps the core waiting, as the bus answered at the decode
    /// ([`C55xBus::fetch_wait`], saturated to 32 bits).
    pub fetch_wait: u32,
    /// Whether the instruction cache serves its fetches while CAEN is set, as the bus answered at the decode
    /// ([`C55xBus::cacheable`]).
    pub cacheable: bool,
    /// The first rule its bytes alone break, as the P unit's code (`crate::unit::p::static_rule`; 0 for none); the
    /// gate stops there.
    pub rule: u8,
    /// Its first instruction carries a pair's second's mark with nothing before it ([`Insn::pairs_with_previous`]), a
    /// tripwire the core counts.
    pub second_alone: bool,
    /// One of its instructions is an `XCC`/`XCCPART` row (`unit::p::xcc::is_xcc`); without one and no standalone
    /// `XCC`'s verdict pending, the P unit's conditional-execution gate has nothing to decide.
    pub xcc: bool,
}

/// A bundle's second instruction (a parallel pair's), with the soft-dual packet the two are, if they are one.
struct Second<B: C55xBus> {
    op: Op<B>,
    /// The soft-dual packet the bundle is (its two instructions `a` and `b`), decoded whole.
    soft_dual: Option<Insn>,
    /// The hardware extensions' operation the pair is, if it holds one of their encodings ([`crate::copr`]).
    copr: Option<Copr>,
}

impl<B: C55xBus> Clone for Second<B> {
    fn clone(&self) -> Second<B> {
        Second {
            op: self.op,
            soft_dual: self.soft_dual,
            copr: self.copr,
        }
    }
}

// by hand: a derive would ask `B: Copy` of the bus
impl<B: C55xBus> Clone for Op<B> {
    fn clone(&self) -> Op<B> {
        *self
    }
}

impl<B: C55xBus> Copy for Op<B> {}

impl<B: C55xBus> core::fmt::Debug for Op<B> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Op")
            .field("pc", &self.pc)
            .field("insn", &self.insn)
            .field("row", &self.row)
            .field("handler", &self.handler.is_some())
            .field("dual", &self.dual)
            .finish()
    }
}

impl<B: C55xBus> Clone for Bundle<B> {
    fn clone(&self) -> Bundle<B> {
        Bundle {
            a: self.a,
            second: self.second.clone(),
            stop: self.stop.clone(),
            next: self.next,
            end: self.end,
            fetch_wait: self.fetch_wait,
            cacheable: self.cacheable,
            rule: self.rule,
            second_alone: self.second_alone,
            xcc: self.xcc,
        }
    }
}

impl<B: C55xBus> core::fmt::Debug for Bundle<B> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Bundle")
            .field("a", &self.a)
            .field("b", &self.b())
            .field("next", &self.next)
            .field("end", &self.end)
            .field("stop", &self.stop())
            .field("fetch_wait", &self.fetch_wait)
            .field("cacheable", &self.cacheable)
            .field("soft_dual", &self.soft_dual())
            .field("rule", &self.rule)
            .field("second_alone", &self.second_alone)
            .field("xcc", &self.xcc)
            .finish()
    }
}

impl<B: C55xBus> Bundle<B> {
    /// A lone bundle of `a` as its decode begins, nothing set but `next` and `end`.
    fn of(a: Op<B>, next: u32, end: u32) -> Bundle<B> {
        Bundle {
            a,
            second: None,
            stop: None,
            next,
            end,
            fetch_wait: 0,
            cacheable: false,
            rule: 0,
            second_alone: false,
            xcc: false,
        }
    }

    /// The second of a parallel pair.
    #[must_use]
    pub fn b(&self) -> Option<&Op<B>> {
        self.second.as_deref().map(|s| &s.op)
    }

    /// The soft-dual packet this bundle is, decoded whole, if it is one.
    #[must_use]
    pub fn soft_dual(&self) -> Option<Insn> {
        self.second.as_deref().and_then(|s| s.soft_dual)
    }

    /// The hardware extensions' operation a parallel pair or soft-dual packet is, if it holds one of their encodings
    /// ([`crate::copr`]); a lone bundle's runs as its instruction's semantics.
    #[must_use]
    pub fn copr(&self) -> Option<&Copr> {
        self.second.as_deref().and_then(|s| s.copr.as_ref())
    }

    /// Whether the bundle holds one of the hardware extensions' encodings ([`crate::copr`]): `copr()` on an instruction,
    /// `copr(k6)` or the 24-bit store.
    #[must_use]
    pub fn holds_copr(&self) -> bool {
        ngfxe_isa_c55x::copr::holds(&self.a.insn) || self.b().is_some_and(|b| ngfxe_isa_c55x::copr::holds(&b.insn))
    }

    /// A stop the decode found (an unknown opcode, a row outside the page model) and its instruction's address.
    #[must_use]
    pub fn stop(&self) -> Option<(u32, Stop)> {
        self.stop.as_deref().copied()
    }

    /// The decoded instruction at `pc`: the second's when `pc` is its address, else the first's; a soft-dual packet
    /// whole.
    #[must_use]
    pub fn insn_at(&self, pc: u32) -> Insn {
        if let Some(p) = self.soft_dual() {
            return p;
        }
        match self.b() {
            Some(b) if b.pc == pc => b.insn,
            _ => self.a.insn,
        }
    }

    /// Whether `other`, decoded at the same address, is the same code: the same instructions by their own bytes (an
    /// [`Insn::word`] holds bytes past them too), joined alike.
    pub(crate) fn same_code(&self, other: &Bundle<B>) -> bool {
        let own = |i: Insn| (i.form, i.len, i.word >> (64 - 8 * u32::from(i.len.clamp(1, 8))));
        let all = |x: &Bundle<B>| {
            (
                own(x.a.insn),
                x.b().map(|b| own(b.insn)),
                x.soft_dual().map(own),
                x.next,
            )
        };
        all(self) == all(other)
    }

    /// The bytes its decode read: `[pc, end)`, its part past 2^24 wrapping to the space's start.
    #[must_use]
    pub const fn span(&self) -> (u32, u32) {
        (self.a.pc, self.end)
    }
}

/// The bytes a bundle's decode fetches: two instructions of at most nine bytes each, and slack. A translator's
/// decode-ahead and its copies of a bundle's bytes use this window too.
pub const FETCH: usize = 24;

/// Decodes the bundle at `pc` from `bus` (the core's, or a copy for [`crate::Lead3::decode_from`]) with the semantics
/// of `table`; a bundle that cannot run carries its stop.
pub(crate) fn decode_bundle<B: C55xBus, S: C55xBus + ?Sized>(
    bus: &mut S,
    table: &Table<B>,
    page: PageModel,
    pc: u32,
) -> Bundle<B> {
    let mut buf = [0u8; FETCH];
    let n = bus.fetch(pc, &mut buf).min(FETCH);
    decode_bytes(bus, table, page, pc, &buf[..n])
}

/// [`decode_bundle`] of `bytes`, what `bus`'s fetch gave at `pc` (at most [`FETCH`]).
pub(crate) fn decode_bytes<B: C55xBus, S: C55xBus + ?Sized>(
    bus: &mut S,
    table: &Table<B>,
    page: PageModel,
    pc: u32,
    bytes: &[u8],
) -> Bundle<B> {
    let n = bytes.len();
    let a = op(bytes, pc, table, page);
    // what the decode reads: this instruction and, for the E bit, as much of the next as one instruction can take
    let read = (a.size() as usize + MAX_LEN).min(n).max(1);
    // the span's end unmasked: masked, a read that wrapped past the space's end would leave a one-byte span, and a
    // write into the rest would miss the bundle
    let mut bundle = Bundle::of(a, (pc + a.size()) & PROG_MASK, pc + read as u32);
    if n == 0 {
        bundle.stop = Some(Box::new((pc, Stop::program_fetch(pc))));
        return bundle;
    }
    if let Some(s) = op_stop(&a, page) {
        bundle.stop = Some(Box::new((pc, s)));
        return bundle;
    }
    // a soft-dual packet: its two instructions, run as a parallel pair; it pairs with nothing after it
    if let Some(p) = a.insn.soft_dual() {
        bundle.a = member(p.first, pc, table);
        bundle.second = Some(Box::new(Second {
            op: member(p.second, pc, table),
            soft_dual: Some(a.insn),
            copr: ngfxe_isa_c55x::copr::of(&p.first.insn, Some(&p.second.insn), true),
        }));
        bundle.next = (pc + u32::from(p.len)) & PROG_MASK;
        bundle.fetch_wait = saturated(bus.fetch_wait(pc, u32::from(p.len)));
        bundle.cacheable = bus.cacheable(pc);
        return with_rules(bundle);
    }
    // the next instruction joins this one when it is a pair's second (its E bit, or the 0x9E or 0x9F XCC/XCCPART the
    // decoder marks). Bytes the page model reads as no instruction (a Lead3 row under revision 2) carry no enable bit:
    // a pair is two instructions, one with a parallel enable bit (SPRU374G §2.2) \[C:doc\]. So this one runs alone, as
    // the N-version reference runs it, and those bytes stop at their own boundary.
    let rest = bytes.get(a.size() as usize..).unwrap_or(&[]);
    if !rest.is_empty() {
        let b = op(rest, bundle.next, table, page);
        if matches!(b.insn.form, Form::Known(_)) && op_stop(&b, page).is_none() && b.insn.pairs_with_previous() {
            bundle.next = (bundle.next + b.size()) & PROG_MASK;
            let copr = ngfxe_isa_c55x::copr::of(&bundle.a.insn, Some(&b.insn), false);
            bundle.second = Some(Box::new(Second {
                op: b,
                soft_dual: None,
                copr,
            }));
        }
    }
    // a lone instruction of the hardware extensions': their operation is its semantics (`crate::copr`)
    if bundle.second.is_none() && ngfxe_isa_c55x::copr::holds(&bundle.a.insn) {
        bundle.a.handler = Some(crate::copr::lone);
    }
    bundle.fetch_wait = saturated(bus.fetch_wait(pc, bundle.next.wrapping_sub(pc) & PROG_MASK));
    bundle.cacheable = bus.cacheable(pc);
    with_rules(bundle)
}

/// `bundle` with what its bytes alone decide: the P unit's static rules, the lone second's tripwire, the `XCC` mark.
fn with_rules<B: C55xBus>(mut bundle: Bundle<B>) -> Bundle<B> {
    bundle.rule = crate::unit::p::static_rule(&bundle);
    bundle.second_alone = bundle.a.insn.pairs_with_previous();
    bundle.xcc = crate::unit::p::xcc::is_xcc(&bundle.a) || bundle.b().is_some_and(crate::unit::p::xcc::is_xcc);
    bundle
}

/// A bundle's fetch wait in 32 bits, saturated.
fn saturated(ticks: u64) -> u32 {
    u32::try_from(ticks).unwrap_or(u32::MAX)
}

/// The stop an instruction's decode implies, if any.
pub(crate) fn op_stop<B: C55xBus>(o: &Op<B>, page: PageModel) -> Option<Stop> {
    match o.insn.form {
        Form::Unknown(u) => Some(Stop::Unknown(u)),
        Form::Known(k) => {
            if page == PageModel::Rev2 && !ROWS[usize::from(k.row)].is_in(Rows::Rev2) {
                Some(Stop::NotInModel(k.row))
            } else {
                None
            }
        }
    }
}

/// Decodes one instruction at the start of `bytes` with the page model's rows. The Lead3's list revision 2's six
/// extended-register rows as stops; revision 2's ([`Rows::Rev2`]) decode them, and where they have no row for the bytes
/// a Lead3 row's decode is kept, so such a row stops as [`Stop::NotInModel`].
pub(crate) fn op<B: C55xBus>(bytes: &[u8], pc: u32, table: &Table<B>, page: PageModel) -> Op<B> {
    if page == PageModel::Lead3Mdp {
        return op_of(decode(bytes), pc, table);
    }
    let insn = decode_with(bytes, Rows::Rev2);
    if insn.known().is_some() {
        return op_of(insn, pc, table);
    }
    // a soft-dual packet with a member of the Lead3's own is none of revision 2's (the delta register's R2-SOFT-DUAL)
    let lead3 = decode(bytes);
    let row = lead3.known().is_some_and(|k| k.row != SOFT_DUAL_ROW);
    op_of(if row { lead3 } else { insn }, pc, table)
}

/// A soft-dual packet's member at the packet's address `pc`, as the N-version reference reports a packet's stop.
fn member<B: C55xBus>(m: Member, pc: u32, table: &Table<B>) -> Op<B> {
    let mut o = op_of(m.insn, pc, table);
    o.dual = m.dual;
    o
}

/// An [`Op`] of a decoded instruction: its fields and its semantics.
fn op_of<B: C55xBus>(insn: Insn, pc: u32, table: &Table<B>) -> Op<B> {
    let mut o = Op {
        pc,
        insn,
        row: 0,
        values: [0; MAX_FIELDS],
        nfields: 0,
        mem: None,
        form: None,
        xyc: [NO_FIELD; 3],
        handler: None,
        dual: None,
    };
    if let Form::Known(k) = insn.form {
        o.row = k.row;
        if let Some(f) = FIELDS.get(usize::from(k.row)) {
            o.nfields = f.n;
            for i in 0..usize::from(f.n) {
                o.values[i] = gather(insn.word, &f.runs[i][..usize::from(f.nruns[i])]);
            }
        }
        o.handler = table.get(k.row);
        o.xyc = XYC.map(|letter| o.slot(letter).map_or(NO_FIELD, |i| o.values[i] as u8));
    }
    o.mem = insn.mem_byte().map(|m| (m, insn.known().map_or(0, |k| k.ext)));
    o.form = o.mem.map(|(m, _)| mem_mode(m));
    o
}

/// The most runs of consecutive opcode bits one field takes (a compile-time check holds it).
const RUNS: usize = 4;

/// A row's fields as [`op_of`] extracts them, read from its bit pattern at compile time: the first [`MAX_FIELDS`]
/// letters in [`ngfxe_isa_c55x::field::letters`]' order, each one's width, and its bits as runs (first bit counted from
/// the opcode word's bit 63, length), most significant first, as [`ngfxe_isa_c55x::field::extract`] concatenates them.
#[derive(Clone, Copy)]
struct RowFields {
    n: u8,
    /// Each letter's place in `letters` by its low six bits (distinct for the ASCII letters), [`NONE`] for none.
    index: [u8; 64],
    letters: [u8; MAX_FIELDS],
    widths: [u8; MAX_FIELDS],
    nruns: [u8; MAX_FIELDS],
    runs: [[(u8, u8); RUNS]; MAX_FIELDS],
}

impl RowFields {
    /// No field.
    const EMPTY: RowFields = RowFields {
        n: 0,
        index: [NONE; 64],
        letters: [0; MAX_FIELDS],
        widths: [0; MAX_FIELDS],
        nruns: [0; MAX_FIELDS],
        runs: [[(0, 0); RUNS]; MAX_FIELDS],
    };

    /// Where field `letter` is kept among the first `n`: one lookup by its low six bits, checked against the letter.
    fn slot(&self, letter: u8, n: u8) -> Option<usize> {
        let i = usize::from(self.index[usize::from(letter & 63)]);
        (i < usize::from(n) && self.letters[i] == letter).then_some(i)
    }
}

/// [`RowFields`] of `row`, from [`ngfxe_isa_c55x::field::letters`] and [`ngfxe_isa_c55x::field::positions`], the
/// positions folded into runs.
const fn row_fields(row: &Row) -> RowFields {
    let mut f = RowFields::EMPTY;
    let (letters, n) = field::letters(row);
    while (f.n as usize) < n && (f.n as usize) < MAX_FIELDS {
        let k = f.n as usize;
        let c = letters[k];
        f.letters[k] = c;
        f.index[(c & 63) as usize] = f.n;
        let (at, width) = field::positions(row, c);
        let mut j = 0;
        while j < width as usize {
            let r = f.nruns[k] as usize;
            if j > 0 && at[j] == at[j - 1] + 1 {
                f.runs[k][r - 1].1 += 1;
            } else {
                assert!(r < RUNS, "a field in more runs than RUNS");
                f.runs[k][r] = (at[j], 1);
                f.nruns[k] += 1;
            }
            j += 1;
        }
        f.widths[k] = width;
        f.n += 1;
    }
    f
}

/// [`RowFields::index`]'s mark for no field.
const NONE: u8 = u8::MAX;

/// Every row's [`RowFields`], by row.
static FIELDS: [RowFields; ROWS.len()] = {
    let mut t = [RowFields::EMPTY; ROWS.len()];
    let mut i = 0;
    while i < ROWS.len() {
        t[i] = row_fields(&ROWS[i]);
        i += 1;
    }
    t
};

/// A field's value in opcode word `word` from its runs ([`ngfxe_isa_c55x::field::extract`]'s concatenation).
fn gather(word: u64, runs: &[(u8, u8)]) -> u32 {
    let mut v: u64 = 0;
    for &(start, len) in runs {
        let (start, len) = (u32::from(start), u32::from(len));
        v = (v << len) | ((word >> (64 - start - len)) & ((1u64 << len) - 1));
    }
    v as u32
}

/// Sets in the cache (a power of two): 8,192; at 128 bytes a bundle, 16,384 entries make 2 MiB. Measured on a call on
/// 04.08 (~16.6 K distinct bundles): 8,192 sets decode half as often as 4,096 (75 K against 157 K in 5 M steps).
const SETS: usize = 8192;
/// Bundles a set holds: two, the least recently used replaced. Measured in LLE mode on RM-37 04.40's start-up tune:
/// two ways of 4,096 sets decoded 164 K times, a direct-mapped table of 4,096 1.81 M (every miss a conflict, ~240 ns).
const WAYS: usize = 2;
/// Entries in the cache.
const ENTRIES: usize = SETS * WAYS;
/// Program pages of 256 bytes over the 24-bit space.
const PAGES: usize = 1 << 16;

/// The address an empty slot holds: past the 24-bit program space, so no fetch matches it.
const EMPTY: u32 = u32::MAX;

/// The program space's size; a span past it wraps to the start.
const SPACE: u32 = 1 << 24;

/// The cache: a two-way set-associative table of bundles and a bitmap of the program pages their bytes lie in.
pub(crate) struct Cache<B: C55xBus> {
    /// Each entry's address ([`EMPTY`] for none), kept apart from the entries so a lookup reads 4 bytes a way, not a
    /// bundle's first line.
    tags: Box<[u32]>,
    /// Set `s`'s bundles at `WAYS * s ..`.
    entries: Box<[Bundle<B>]>,
    /// Each set's way to replace next: the least recently used.
    victim: Box<[u8]>,
    pages: Box<[u64]>,
    /// The pages marked, each time one was not ([`crate::Lead3::code_marks`]).
    marks: u64,
    /// Bundles decoded (a miss each).
    pub(crate) misses: u64,
    /// The writes that met a marked page and the flushes ([`CodeEpoch`]).
    epoch: CodeEpoch,
}

/// How often pre-decoded code was dropped: a translator reads it to know a block it made may be stale. Derived, not
/// state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CodeEpoch {
    /// Writes that met a page of [`crate::Lead3::code_pages`] (the core's own, or a range another master or a device
    /// rewrote), whether or not a cached bundle was dropped.
    pub writes: u64,
    /// Flushes of the whole cache: each clears [`crate::Lead3::code_pages`].
    pub flushes: u64,
}

impl<B: C55xBus> Cache<B> {
    pub(crate) fn new() -> Cache<B> {
        let empty = Bundle::of(op(&[], EMPTY, &Table::empty(), PageModel::Lead3Mdp), 0, 0);
        Cache {
            tags: vec![EMPTY; ENTRIES].into_boxed_slice(),
            entries: vec![empty; ENTRIES].into_boxed_slice(),
            victim: vec![0u8; SETS].into_boxed_slice(),
            pages: vec![0u64; PAGES / 64].into_boxed_slice(),
            marks: 0,
            misses: 0,
            epoch: CodeEpoch::default(),
        }
    }

    const fn set(pc: u32) -> usize {
        ((pc ^ (pc >> 11)) as usize) & (SETS - 1)
    }

    /// [`Cache::get`] with its hits inline: the two ways' tags are compared here and the replacement order updated as
    /// `get` does; only a miss goes to `get`.
    #[inline(always)]
    pub(crate) fn get_inline(&mut self, bus: &mut B, table: &Table<B>, page: PageModel, pc: u32) -> &Bundle<B> {
        let s = Self::set(pc);
        let first = WAYS * s;
        if self.tags[first] == pc {
            self.victim[s] = 1;
            return &self.entries[first];
        }
        if self.tags[first + 1] == pc {
            self.victim[s] = 0;
            return &self.entries[first + 1];
        }
        self.get(bus, table, page, pc)
    }

    /// The bundle at `pc`, decoding it on a miss into its set's least recently used way.
    pub(crate) fn get(&mut self, bus: &mut B, table: &Table<B>, page: PageModel, pc: u32) -> &Bundle<B> {
        let s = Self::set(pc);
        let first = WAYS * s;
        let e = if self.tags[first] == pc {
            self.victim[s] = 1;
            first
        } else if self.tags[first + 1] == pc {
            self.victim[s] = 0;
            first + 1
        } else {
            self.misses += 1;
            let st = decode_bundle(bus, table, page, pc);
            let (lo, hi) = st.span();
            self.mark_span(lo, hi);
            let w = usize::from(self.victim[s] & 1);
            self.victim[s] = (w as u8) ^ 1;
            self.tags[first + w] = pc;
            self.entries[first + w] = st;
            first + w
        };
        &self.entries[e]
    }

    /// Marks the pages of a decoded bundle's span `[lo, hi)` as code, its part past 2^24 wrapping to the start.
    pub(crate) fn mark_span(&mut self, lo: u32, hi: u32) {
        self.mark(lo, hi.min(SPACE));
        if hi > SPACE {
            self.mark(0, hi - SPACE);
        }
    }

    /// The bundle at `pc` if the cache holds it, the replacement order untouched ([`crate::Lead3::decode_quiet`]).
    pub(crate) fn peek(&self, pc: u32) -> Option<&Bundle<B>> {
        let first = WAYS * Self::set(pc);
        (first..first + WAYS)
            .find(|&e| self.tags[e] == pc)
            .map(|e| &self.entries[e])
    }

    /// The pages where decoded code may lie ([`crate::Lead3::code_pages`]).
    pub(crate) fn pages(&self) -> &[u64] {
        &self.pages
    }

    /// [`crate::Lead3::code_marks`].
    pub(crate) const fn marks(&self) -> u64 {
        self.marks
    }

    /// [`crate::Lead3::code_epoch`].
    pub(crate) const fn epoch(&self) -> CodeEpoch {
        self.epoch
    }

    fn mark(&mut self, lo: u32, hi: u32) {
        let mut p = lo >> 8;
        while p <= (hi - 1) >> 8 && (p as usize) < PAGES {
            let (word, bit) = (&mut self.pages[p as usize / 64], 1 << (p % 64));
            self.marks += u64::from(*word & bit == 0);
            *word |= bit;
            p += 1;
        }
    }

    /// Whether a bundle's bytes may lie in `[lo, hi)`, `hi` above `lo`.
    fn marked(&self, lo: u32, hi: u32) -> bool {
        let mut p = lo >> 8;
        while p <= (hi - 1) >> 8 && (p as usize) < PAGES {
            if self.pages[p as usize / 64] & (1 << (p % 64)) != 0 {
                return true;
            }
            p += 1;
        }
        false
    }

    /// Drops every bundle whose bytes overlap program bytes `[lo, hi)`. Returns how many.
    pub(crate) fn invalidate(&mut self, lo: u32, hi: u32) -> u32 {
        if hi <= lo || !self.marked(lo, hi) {
            return 0;
        }
        self.epoch.writes += 1;
        if hi - lo == 2 && hi <= SPACE {
            return self.invalidate_word(lo, hi);
        }
        let mut dropped = 0;
        let meets = |a: u32, b: u32| a < hi && lo < b;
        for (tag, st) in self.tags.iter_mut().zip(self.entries.iter()) {
            let (a, b) = st.span();
            if *tag != EMPTY && (meets(a, b.min(SPACE)) || (b > SPACE && meets(0, b - SPACE))) {
                *tag = EMPTY;
                dropped += 1;
            }
        }
        dropped
    }

    /// A word write can only meet a bundle starting in the word or up to `FETCH - 1` bytes before it.
    /// Check both ways at each such address, including starts across the wrap. The exact span includes
    /// the lookahead for a pair and can be shorter than the fetch window.
    fn invalidate_word(&mut self, lo: u32, hi: u32) -> u32 {
        let mut dropped = 0;
        for back in 0..=FETCH as u32 {
            let pc = (hi - 1).wrapping_sub(back) & PROG_MASK;
            let first = WAYS * Self::set(pc);
            for slot in first..first + WAYS {
                if self.tags[slot] != pc {
                    continue;
                }
                let (_, end) = self.entries[slot].span();
                if (pc < hi && lo < end) || (end > SPACE && lo < end - SPACE) {
                    self.tags[slot] = EMPTY;
                    dropped += 1;
                }
            }
        }
        dropped
    }

    /// Drops everything.
    pub(crate) fn flush(&mut self) {
        self.epoch.flushes += 1;
        for tag in self.tags.iter_mut() {
            *tag = EMPTY;
        }
        for p in self.pages.iter_mut() {
            *p = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use ngfxe_isa_c55x::field::letters;
    use ngfxe_isa_c55x::table::ROWS;

    use super::{Cache, EMPTY, FETCH, MAX_FIELDS, PROG_MASK, SPACE, WAYS};
    use crate::harness::BareBus;

    /// Keep the full scan as a reference, including the case where a page stays marked after eviction.
    fn compare_invalidation(c: &mut Cache<BareBus>, lo: u32, hi: u32) {
        let mut tags = c.tags.clone();
        let mut epoch = c.epoch;
        let mut dropped = 0;
        if hi > lo && c.marked(lo, hi) {
            epoch.writes += 1;
            let meets = |a: u32, b: u32| a < hi && lo < b;
            for (tag, st) in tags.iter_mut().zip(c.entries.iter()) {
                let (a, b) = st.span();
                if *tag != EMPTY && (meets(a, b.min(SPACE)) || (b > SPACE && meets(0, b - SPACE))) {
                    *tag = EMPTY;
                    dropped += 1;
                }
            }
        }
        let (pages, victim, misses) = (c.pages.clone(), c.victim.clone(), c.misses);
        assert_eq!(c.invalidate(lo, hi), dropped, "drops at {lo:X}..{hi:X}");
        assert!(c.tags == tags, "tags at {lo:X}..{hi:X}");
        assert_eq!(c.epoch, epoch);
        assert!(c.pages == pages && c.victim == victim);
        assert_eq!(c.misses, misses);
    }

    /// Seed only the fields that invalidation inspects. Give the other way a different page with the same set.
    fn seed(c: &mut Cache<BareBus>, pc: u32, len: u32, way: usize) {
        let set = Cache::<BareBus>::set(pc);
        let alias = pc ^ (1 << 13) ^ (1 << 2);
        assert_eq!(Cache::<BareBus>::set(alias), set);
        for (slot, start) in [(set * WAYS + way, pc), (set * WAYS + (way ^ 1), alias)] {
            c.tags[slot] = start;
            c.entries[slot].a.pc = start;
            c.entries[slot].end = start + len;
            c.mark_span(start, start + len);
        }
        c.victim[set] = way as u8;
    }

    #[test]
    fn a_word_write_matches_the_full_scan_in_both_ways_and_across_wrap() {
        let mut c = Cache::<BareBus>::new();
        compare_invalidation(&mut c, 0, 2);
        for lo in [0u32, 1, 0xFE, 0xFF, 0x100, 0x800, SPACE - 2] {
            for way in 0..WAYS {
                for back in 0..=FETCH as u32 + 2 {
                    let pc = (lo + 2).wrapping_sub(back) & PROG_MASK;
                    for len in [1, 2, FETCH as u32] {
                        c.flush();
                        seed(&mut c, pc, len, way);
                        compare_invalidation(&mut c, lo, lo + 2);
                    }
                }
            }
        }
    }

    #[test]
    fn writes_match_the_full_scan_with_overlapping_bundles_and_stale_page_marks() {
        let mut c = Cache::<BareBus>::new();
        for pc in 0xF0..0x112 {
            seed(&mut c, pc, 12, (pc & 1) as usize);
        }
        compare_invalidation(&mut c, 0x100, 0x102);
        compare_invalidation(&mut c, 0x100, 0x102);
        compare_invalidation(&mut c, 0x100, 0x100);
        compare_invalidation(&mut c, 0x105, 0x106);
        compare_invalidation(&mut c, 0xF8, 0x200);
    }

    /// The count of marks moves with each page newly marked and with no other; one marked again after a flush counts.
    #[test]
    fn a_page_counts_when_it_is_marked_anew() {
        let mut c = Cache::<BareBus>::new();
        let marked = |c: &mut Cache<BareBus>, lo, hi| {
            let was = (c.marks(), c.pages().to_vec());
            c.mark_span(lo, hi);
            let new = c.pages().iter().zip(&was.1).map(|(a, b)| (a ^ b).count_ones());
            assert_eq!(c.marks() - was.0, u64::from(new.sum::<u32>()));
            c.marks()
        };
        assert_eq!(marked(&mut c, 0x100, 0x102), 1);
        assert_eq!(marked(&mut c, 0x110, 0x1F0), 1, "the same page");
        assert_eq!(marked(&mut c, 0x1F0, 0x301), 3, "two more beside it");
        assert_eq!(marked(&mut c, SPACE - 2, SPACE + 2), 5, "the last page and the first");
        c.flush();
        assert_eq!(marked(&mut c, 0x100, 0x102), 6);
    }

    /// The compile-time table gives the pattern scan's fields: every row's letters, and each field's width and value
    /// for each single bit of the opcode word (extraction gathers bits, so the 64 single bits decide it), all ones and
    /// none.
    #[test]
    fn the_fields_table_is_the_patterns_scan() {
        use ngfxe_isa_c55x::field::extract;
        for (r, row) in ROWS.iter().enumerate() {
            let f = &super::FIELDS[r];
            let (ls, n) = letters(row);
            assert_eq!(&f.letters[..usize::from(f.n)], &ls[..n.min(MAX_FIELDS)], "{}", row.bits);
            let words = (0..64).map(|b| 1u64 << b).chain([0, u64::MAX]);
            for w in words {
                for i in 0..usize::from(f.n) {
                    let runs = &f.runs[i][..usize::from(f.nruns[i])];
                    assert_eq!(
                        Some((super::gather(w, runs), f.widths[i])),
                        extract(row, w, f.letters[i]),
                        "{} {} {w:#x}",
                        row.bits,
                        f.letters[i] as char
                    );
                }
            }
        }
    }

    /// A field's place found through the index is the one a search of the row's letters finds, for every byte.
    #[test]
    fn the_fields_index_is_the_letters_search() {
        for f in &super::FIELDS {
            for c in 0..=u8::MAX {
                let want = f.letters[..usize::from(f.n)].iter().position(|&l| l == c);
                assert_eq!(f.slot(c, f.n), want, "{c}");
            }
        }
    }

    /// The dual and coefficient fields `Op::xyc` keeps are narrower than a byte in every row, so no value is cut or
    /// read as [`super::NO_FIELD`].
    #[test]
    fn the_dual_fields_fit_a_byte() {
        for (r, row) in ROWS.iter().enumerate() {
            let f = &super::FIELDS[r];
            for letter in super::XYC {
                if let Some(i) = f.slot(letter, f.n) {
                    assert!(f.widths[i] < 8, "{} {}", row.bits, letter as char);
                }
            }
        }
    }

    #[test]
    fn every_row_fits_an_op() {
        for r in ROWS {
            let (_, n) = letters(r);
            assert!(n <= MAX_FIELDS, "{} has {n} fields", r.bits);
        }
    }
}
