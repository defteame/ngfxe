// SPDX-License-Identifier: MPL-2.0

//! The comparison layer of `dsp r2-compare` (the radare2 comparison): one instruction start, our decode against
//! radare2's reading of the same bytes, put in a [`Category`].
//!
//! **Equal readings compare equal, and nothing else does.** Both texts are taken apart the same way ([`Text`]: the
//! parallel mark, the `.CR`/`.LR` suffix, each `::` half's mnemonic and operands) and compared operand by operand as
//! values: every number is read as its value (TI's `0FFFFh`, the C language's `0xFFFF`, radare2's `#Dh`, decimal), and
//! each number of ours is matched to the field it prints ([`Slot`], from our row's template), so that radare2's other
//! spelling of the same field value compares equal — and only that. The rules, each with an example in its test:
//!
//! 1. **Spelling** ([`operand`]): case, spaces and `#` are not compared; `*abs16(#k16)` is radare2's `abs16(k16)`
//!    (SPRU374G Table 6-2 p. 6-15 spells the mode `ABS16(#k16)`); the parallel mark with the qualifier
//!    (`||.lr not ar4, ar7`) is ours with the qualifier on the mnemonic (`|| NOT.LR AR4, AR7`).
//! 2. **Relative labels** ([`Slot::Label`]): radare2 prints the offset field (`b 0x15`, `bcc 0xF7, !tc2`,
//!    `rptblocal 0x08`), ours the address it names. SPRU374G gives each `lx`/`Lx` label as an unsigned or signed offset
//!    "relative to the program counter" (p. 1-4; B, BCC, CALL, CALLCC, RPTB, RPTBLOCAL, the compare-and-branch and the
//!    `ARn_mod != #0` forms); the PC is the address after the instruction, as the firmware's branch landings decide
//!    \[D\]. The layer turns radare2's field of `w` bits (zero-extended for `l`, sign-extended for `L`, and no wider
//!    than `w` bits) into `address + length + offset` and compares that with our target; the base is common to both, so
//!    equality is the field's.
//! 3. **Signed fields** ([`Slot::Signed`]): radare2 prints `K8`, `K16`, `SHIFTW` and the `K16` offsets of
//!    `*ARn(#K16)`, `*+ARn(#K16)`, `*CDP(#K16)`, `*+CDP(#K16)` as their unsigned bits (`aadd 0xFD, sp` for `AADD #-3,
//!    SP`, `*+ar4(0xFFFD)` for `*+AR4(#-3)`, `sfts ac2, 0x3D` for `SFTS AC2, #-3, AC2`); the same `w`-bit field value,
//!    `w` our field's width (Table 6-2: `K`, `SHIFTW` six bits), compares equal.
//! 4. **Optional operands** ([`optional`]): the manual's `[src,] dst`, `[ACx,] ACy`, `[, ACy]` and `ACy[, ACy]`
//!    (SPRU374G Table 1-1's brackets; `ADD [src,] dst` p. 5-9, `SFTS ACx, #SHIFTW[, ACy]` p. 5-406, `MAC[R] ACx, Tx,
//!    ACy[, ACy]` p. 5-163): a spelling without the operand means it equals its partner — the destination, `ACx` for
//!    `[, ACy]` — so ours, which always prints it, equals radare2's without it only when the two operands are one
//!    register.
//! 5. **radare2's placeholders** ([`Category::R2Placeholder`]): where radare2 prints its template's placeholder
//!    (`btst Baddr, ar1, tc1`, `bcc 0x001B, ARn_mod ! = #0`) the operand is not compared; every other one is.
//!
//! Every other difference is a disagreement: a category of radare2's gap when it is one of the documented ones (their
//! evidence on synthetic bytes, `--synthetic`), else `r2-invalid`, `length`, `mnemonic` or `operands` — the classes
//! to triage against the manual.

use ngfxe_isa_c55x::decode::{Form, Insn, Unknown, decode};
use ngfxe_isa_c55x::operand::{CondText, MemMode, cond_text, mem_mode};
use ngfxe_isa_c55x::table::{Cite, Qual, ROWS};
use ngfxe_isa_c55x::{Disasm, Modes};

/// How one instruction start compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Category {
    /// Same length, parallel mark, qualifier, mnemonics and operand values.
    Agree,
    /// radare2 stops before the qualifier bytes after the instruction (`mmap`, `port` always; `.CR`/`.LR` after an
    /// extension); everything before them agrees.
    R2Qualifier,
    /// radare2 takes the extension's first byte for a `.CR`/`.LR` qualifier when it has that value, and counts one byte
    /// more; the rest agrees.
    R2QualifierInExtension,
    /// radare2 takes a `.CR`/`.LR` byte and prints no suffix (`nop` for `NOP.CR`); the rest agrees.
    R2DropsQualifier,
    /// radare2 prints no parallel mark on `RETI` with its parallel-enable bit set; the rest agrees.
    R2DropsParallel,
    /// radare2's `*(#k23)` address is the extension's three bytes with bit 7 of the last cleared, where SPRU374G §3.2.2
    /// discards the extension's most significant bit; the rest agrees.
    R2K23Address,
    /// radare2 prints its template's placeholder (`Baddr`, `ARn_mod`) for an operand; the rest agrees.
    R2Placeholder,
    /// A two-accumulator row read radare2's way: its two `DD` fields exchanged, and a dual MAC's `uu` as one bit a
    /// multiplication; the firmware reads them as ours does \[C:fw\]; the rest agrees.
    R2DualFields,
    /// A Table 6-1 row radare2 has no row for (it reads every encoding as invalid).
    R2LacksRow,
    /// `MOV dbl(Lmem), pair(TAx)` with an accumulator's code, which radare2 reads as the `MOV pair(HI(ACx)),
    /// dbl(Lmem)` its table misplaces under this head.
    R2MisplacedRow,
    /// radare2 decodes as opcode bits the bits SPRU374G's row reserves (`x`), or reads an `x` bit set as invalid.
    R2ReservedBits,
    /// radare2 crashed reading the instruction.
    R2Crash,
    /// A Lead3 delta row (the MDP forms, `NOP_16`, the soft-dual packets): radare2 has no row for it.
    R2Delta,
    /// A head or sub-code that SPRU374G leaves unassigned, or a stray qualifier, which radare2 decodes anyway.
    R2DecodesUnassigned,
    /// A listed Lead3 stop (the extended-register rows), which radare2 decodes as revision 2.
    R2DecodesStop,
    /// Neither decodes the bytes.
    BothUnknown,
    /// An assigned row whose condition or swap code Table 6-2 reserves: radare2 reads invalid, ours the row with the
    /// field marked (`cond?6Ch`, `SWAP ?33h`); the manual defines no instruction there.
    ReservedField,
    /// Two qualifier bytes after one instruction: ours takes both, radare2 one; the manual gives one qualifier an
    /// instruction.
    TwoQualifiers,
    /// We decode a Table 6-1 row where radare2 says invalid, for no documented reason.
    R2Invalid,
    /// Some other length.
    Length,
    /// The same length but another mnemonic.
    Mnemonic,
    /// The same length and mnemonic but other operands or another parallel mark.
    Operands,
}

impl Category {
    pub(crate) const ALL: [Category; 22] = [
        Category::Agree,
        Category::R2Qualifier,
        Category::R2QualifierInExtension,
        Category::R2DropsQualifier,
        Category::R2DropsParallel,
        Category::R2K23Address,
        Category::R2Placeholder,
        Category::R2DualFields,
        Category::R2LacksRow,
        Category::R2MisplacedRow,
        Category::R2ReservedBits,
        Category::R2Crash,
        Category::R2Delta,
        Category::R2DecodesUnassigned,
        Category::R2DecodesStop,
        Category::BothUnknown,
        Category::ReservedField,
        Category::TwoQualifiers,
        Category::R2Invalid,
        Category::Length,
        Category::Mnemonic,
        Category::Operands,
    ];

    /// The report's name.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Category::Agree => "agree",
            Category::R2Qualifier => "r2-qualifier",
            Category::R2QualifierInExtension => "r2-qualifier-in-ext",
            Category::R2DropsQualifier => "r2-drops-qualifier",
            Category::R2DropsParallel => "r2-drops-parallel",
            Category::R2K23Address => "r2-k23-address",
            Category::R2Placeholder => "r2-placeholder",
            Category::R2DualFields => "r2-dual-fields",
            Category::R2LacksRow => "r2-lacks-row",
            Category::R2MisplacedRow => "r2-misplaced-row",
            Category::R2ReservedBits => "r2-reserved-bits",
            Category::R2Crash => "r2-crash",
            Category::R2Delta => "r2-delta",
            Category::R2DecodesUnassigned => "r2-decodes-unassigned",
            Category::R2DecodesStop => "r2-decodes-stop",
            Category::BothUnknown => "both-unknown",
            Category::ReservedField => "reserved-field",
            Category::TwoQualifiers => "two-qualifiers",
            Category::R2Invalid => "r2-invalid",
            Category::Length => "length",
            Category::Mnemonic => "mnemonic",
            Category::Operands => "operands",
        }
    }

    /// Whether the category is agreement or a documented one (no triage needed).
    pub(crate) const fn known(self) -> bool {
        !matches!(
            self,
            Category::R2Invalid | Category::Length | Category::Mnemonic | Category::Operands
        )
    }
}

/// radare2's text for an instruction it crashed on.
pub(crate) const CRASH: &str = "<radare2 crashed>";

/// The Table 6-1 rows radare2 6.2.2 has no row for: every encoding reads as invalid (`--synthetic`: 128 samples of
/// each), where SPRU374G Table 6-1 p. 6-13 assigns them (`MOV pair(HI(ACx)), dbl(Lmem)`, `MOV pair(LO(ACx)),
/// dbl(Lmem)`, pp. 5-285 and 5-286) \[C\].
const R2_LACKS: [&str; 2] = [
    "11101011 MMMMMMMM xxss1110", // not-a-model-name: SPRU374G Table 6-1's bits, not a product
    "11101011 MMMMMMMM xxss1111",
];

/// The instruction our decoder reads at `addr` spelled for the comparison: direct operands stack-relative (radare2's
/// `*sp(#k)`), the parallel mark in front.
pub(crate) fn ours(insn: &Insn, addr: u32) -> String {
    let modes = Modes {
        cpl: true,
        ..Modes::default()
    };
    format!(
        "{}{}",
        if insn.parallel() { "|| " } else { "" },
        Disasm::new(insn, addr, modes)
    )
}

/// One instruction's text taken apart: the parallel mark, the `.CR`/`.LR` suffix and each `::` half.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Text {
    pub(crate) parallel: bool,
    /// `cr`, `lr` or empty.
    pub(crate) qual: String,
    pub(crate) halves: Vec<Half>,
}

/// One half of an instruction (`MAC … :: MAC …` has two): its mnemonic and operands, as written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Half {
    pub(crate) mnemonic: String,
    pub(crate) operands: Vec<String>,
}

/// `s` split at its commas outside parentheses.
fn split_commas(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut depth, mut cur) = (0i32, String::new());
    for c in s.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            out.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(c);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_owned());
    }
    out
}

/// Takes a text apart (ours or radare2's): a `; comment` dropped, `||` and radare2's `||.cr`/`||.lr`, the halves at
/// `::`, each half's mnemonic (its `.cr`/`.lr` suffix apart) and operands.
pub(crate) fn parse(text: &str) -> Text {
    let s = text.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    let mut t = Text::default();
    let mut s = s.as_str();
    if let Some(rest) = s.strip_prefix("||") {
        t.parallel = true;
        s = rest.trim_start();
        for q in [".cr", ".lr"] {
            if let Some(rest) = s.strip_prefix(q) {
                t.qual = q[1..].to_owned();
                s = rest.trim_start();
            }
        }
    }
    for half in s.split("::") {
        let half = half.trim();
        let (m, ops) = half.split_once(char::is_whitespace).unwrap_or((half, ""));
        let mnemonic = match m.split_once('.') {
            Some((m, q)) if q == "cr" || q == "lr" => {
                t.qual = q.to_owned();
                m
            }
            _ => m,
        };
        t.halves.push(Half {
            mnemonic: mnemonic.to_owned(),
            operands: split_commas(ops),
        });
    }
    t
}

/// The number at the start of `b` (after a `#`, or at a digit or a minus sign not inside a name): `0x…`, TI's `…h`
/// (a letter first after a `#`: radare2's `#Dh`), or decimal; its value and length.
fn number(b: &[char], after_hash: bool) -> Option<(i64, usize)> {
    let (neg, s) = match b.first() {
        Some('-') => (true, &b[1..]),
        _ => (false, b),
    };
    let ident = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_');
    let sign = |v: i64| if neg { -v } else { v };
    let off = usize::from(neg);
    if s.first() == Some(&'0') && s.get(1) == Some(&'x') {
        let n = s[2..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
        let v = i64::from_str_radix(&s[2..2 + n].iter().collect::<String>(), 16).ok()?;
        return Some((sign(v), off + 2 + n));
    }
    if !(after_hash || s.first().is_some_and(char::is_ascii_digit)) {
        return None;
    }
    let h = s.iter().take_while(|c| c.is_ascii_hexdigit()).count();
    if h > 0 && s.get(h) == Some(&'h') && !ident(s.get(h + 1)) {
        let v = i64::from_str_radix(&s[..h].iter().collect::<String>(), 16).ok()?;
        return Some((sign(v), off + h + 1));
    }
    let d = s.iter().take_while(|c| c.is_ascii_digit()).count();
    if d > 0 && !ident(s.get(d)) {
        let v = s[..d].iter().collect::<String>().parse().ok()?;
        return Some((sign(v), off + d));
    }
    None
}

/// An operand as compared: its text with every number replaced by `N` (lower case, no spaces, no `#`, `*abs16(` as
/// `abs16(`), and the numbers' values in order.
pub(crate) fn operand(s: &str) -> (String, Vec<i64>) {
    let b: Vec<char> = s
        .to_ascii_lowercase()
        .replace("*abs16(", "abs16(")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let (mut out, mut nums) = (String::new(), Vec::new());
    let mut i = 0;
    while i < b.len() {
        let after_hash = b[i] == '#';
        let at = i + usize::from(after_hash);
        let in_name = out
            .chars()
            .last()
            .is_some_and(|p| p.is_ascii_alphanumeric() || p == '_' || p == '.');
        if (after_hash || !in_name)
            && let Some((v, n)) = number(&b[at..], after_hash)
        {
            out.push('N');
            nums.push(v);
            i = at + n;
            continue;
        }
        if !after_hash {
            out.push(b[i]);
        }
        i += 1;
    }
    (out, nums)
}

/// What one number of our operand prints.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// A value both print as the same number.
    Exact,
    /// A signed field of this many bits (radare2 prints its bits unsigned).
    Signed(u8),
    /// A relative label field of this many bits, signed or not: ours prints the address, radare2 the field.
    Label { signed: bool, width: u8 },
    /// The `*(#k23)` address.
    K23,
}

/// Our instruction's context for the rules: its address and length (a label's base) and its row.
#[derive(Clone, Copy)]
pub(crate) struct Ctx<'a> {
    pub(crate) insn: &'a Insn,
    pub(crate) addr: u32,
}

/// The slots of the numbers our rendered operand prints, from the operand's template (`{K} << {f}`: a signed field,
/// then an exact one); `None` when the template's pieces cannot be told apart.
fn slots(ctx: Ctx<'_>, template: &str) -> Vec<Slot> {
    let insn = ctx.insn;
    let mut out = Vec::new();
    let t: Vec<char> = template.chars().collect();
    let mut i = 0;
    let mut lit = String::new();
    let flush = |lit: &mut String, out: &mut Vec<Slot>| {
        out.extend(operand(lit).1.iter().map(|_| Slot::Exact));
        lit.clear();
    };
    while i < t.len() {
        if t[i] != '{' {
            lit.push(t[i]);
            i += 1;
            continue;
        }
        flush(&mut lit, &mut out);
        let end = t[i..].iter().position(|&c| c == '}').map_or(t.len(), |e| i + e);
        let spec: String = t[i + 1..end].iter().collect();
        let (letter, how) = spec.split_once(':').unwrap_or((spec.as_str(), ""));
        let letter = letter.as_bytes().first().copied().unwrap_or(0);
        let whole = template.trim() == format!("{{{spec}}}");
        let width = insn.field(letter).map_or(0, |(_, w)| w);
        match (letter, how) {
            (b'K', "") => out.push(Slot::Signed(width)),
            (b'h', "") => out.push(Slot::Signed(width)),
            (b'L', "") if whole => out.push(Slot::Label { signed: true, width }),
            (b'l', "") if whole => out.push(Slot::Label { signed: false, width }),
            (b'M', "") => out.extend(mem_slots(insn)),
            (b'C', "") => {
                if let Some((v, _)) = insn.field(b'C')
                    && let Some(CondText::Reg { .. }) = cond_text(v as u8)
                {
                    out.push(Slot::Exact);
                }
            }
            (b'k' | b'f' | b'P' | b'A' | b'L' | b'l', _) | (b'K' | b'h', _) => out.push(Slot::Exact),
            _ => {}
        }
        i = end + 1;
    }
    flush(&mut lit, &mut out);
    out
}

/// The slots of the single memory operand's numbers: none for the register and coefficient forms, the `K16` offset
/// (signed), the absolute and I/O addresses and the direct offset (exact), the `k23` address.
fn mem_slots(insn: &Insn) -> Vec<Slot> {
    let (Some(a), Some(k)) = (insn.mem_byte(), insn.known()) else {
        return Vec::new();
    };
    match mem_mode(a) {
        MemMode::Direct(d) if k.quals.has(Qual::Mmap) => {
            if ngfxe_isa_c55x::mmr::name(d).is_some() {
                Vec::new()
            } else {
                vec![Slot::Exact]
            }
        }
        MemMode::Direct(_) | MemMode::Abs16 | MemMode::Port16 => vec![Slot::Exact],
        MemMode::Abs23 => vec![Slot::K23],
        MemMode::Cdp(3 | 4) => vec![Slot::Signed(16)],
        MemMode::Cdp(_) => Vec::new(),
        MemMode::Ar { code: 6 | 7, .. } => vec![Slot::Signed(16)],
        MemMode::Ar { .. } => Vec::new(),
    }
}

/// How two operands compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Same,
    /// The same but radare2's `k23` address, which drops bit 7 of the extension's last byte.
    K23Bit7,
    /// radare2 printed a placeholder.
    Placeholder,
    Different,
}

/// Our operand `o` (its slots `s`) against radare2's `r`.
fn compare_operand(ctx: Ctx<'_>, o: &str, s: &[Slot], r: &str) -> Verdict {
    let (os, on) = operand(o);
    let (rs, rn) = operand(r);
    if rs.contains("baddr") || rs.contains("arn_mod") {
        return Verdict::Placeholder;
    }
    if os != rs || on.len() != rn.len() {
        return Verdict::Different;
    }
    let exact = vec![Slot::Exact; on.len()];
    let slots = if s.len() == on.len() { s } else { &exact };
    let mut v = Verdict::Same;
    for ((&a, &b), &slot) in on.iter().zip(&rn).zip(slots) {
        if a == b {
            continue;
        }
        let ok = match slot {
            Slot::Exact => false,
            Slot::Signed(w) => w < 63 && a < 0 && (0..1 << w).contains(&b) && b == a + (1 << w),
            Slot::Label { signed, width } => {
                let next = i64::from(ctx.addr) + i64::from(ctx.insn.len);
                let fits = (0..1i64 << width).contains(&b);
                let off = if signed && b >= 1 << (width - 1) {
                    b - (1 << width)
                } else {
                    b
                };
                fits && (next + off) & 0xFF_FFFF == a
            }
            Slot::K23 => {
                // radare2 keeps the extension's top bit, which SPRU374G §3.2.2 discards, and drops bit 7 of its last
                // byte: its address is the three bytes with bit 7 cleared
                let raw = raw_ext(ctx.insn).map(i64::from);
                if raw.is_some_and(|r| a == r & 0x7F_FFFF && b == r & !0x80) {
                    v = Verdict::K23Bit7;
                    true
                } else {
                    false
                }
            }
        };
        if !ok {
            return Verdict::Different;
        }
    }
    v
}

/// The three bytes of a `*(#k23)` operand's extension as they stand, the top bit kept.
fn raw_ext(insn: &Insn) -> Option<u32> {
    let (row, k) = (insn.row()?, insn.known()?);
    if k.ext_len != 3 {
        return None;
    }
    let end = 8 * (u32::from(row.len) + 3);
    (end <= 64).then(|| (insn.word >> (64 - end)) as u32 & 0xFF_FFFF)
}

/// Whether an operand is one register (a name, no number).
fn is_register(o: &str) -> bool {
    let (s, n) = operand(o);
    n.is_empty() && !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// The register an operand is or starts with before a shift (`AC2`, `AC2 << #4`, `AC1 >> #16`), in the compared
/// spelling.
fn lead(o: &str) -> Option<String> {
    let (s, _) = operand(o);
    let name: String = s
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .collect();
    let rest = &s[name.len()..];
    let ok = !name.is_empty()
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && (rest.is_empty() || rest.starts_with("<<") || rest.starts_with(">>"));
    ok.then_some(name)
}

/// The operand lists of one half compared, the manual's optional operands allowed for ([`optional`]).
fn compare_operands(ctx: Ctx<'_>, ours: &[String], slots: &[Vec<Slot>], theirs: &[String]) -> Verdict {
    let pairwise = |o: &[String], s: &[Vec<Slot>], r: &[String]| -> Verdict {
        if o.len() != r.len() {
            return Verdict::Different;
        }
        let mut v = Verdict::Same;
        for ((a, sa), b) in o.iter().zip(s).zip(r) {
            match compare_operand(ctx, a, sa, b) {
                Verdict::Same => {}
                Verdict::Different => return Verdict::Different,
                w => v = if v == Verdict::Same { w } else { v },
            }
        }
        v
    };
    if ours.len() == theirs.len() {
        return pairwise(ours, slots, theirs);
    }
    for (o, s, r) in optional(ours, slots, theirs) {
        let v = pairwise(&o, &s, &r);
        if v != Verdict::Different {
            return v;
        }
    }
    Verdict::Different
}

type Lists = (Vec<String>, Vec<Vec<Slot>>, Vec<String>);

/// The manual's optional operands (the module docs, rule 4): the ways one list is the other with its optional operand
/// spelled out. The longer list's last operand is a register and is its partner's — the operand before it (`[src,]
/// dst`, `[ACx,] ACy`, `ACy[, ACy]`, `ACx >> #16[, ACy]`) or, in a list of at most three, the first (`ACx,
/// #SHIFTW[, ACy]`, `ACx, Tx[, ACy]`, `ACx << #SHIFTW[, ACy]`), each the register itself or shifted —, and it is
/// dropped. (The four-operand `MAC[R] ACy, Tx, ACx, ACy`, whose last is its first, has no optional operand.) Ours prints
/// every optional operand (radare2's list is shorter); radare2 prints `MAC[R] ACx, Tx, ACy[, ACy]`'s whole (its list
/// is longer).
fn optional(ours: &[String], slots: &[Vec<Slot>], theirs: &[String]) -> Vec<Lists> {
    let droppable = |l: &[String]| {
        let n = l.len();
        n >= 2 && is_register(&l[n - 1]) && {
            let last = lead(&l[n - 1]);
            last == lead(&l[n - 2]) || (n <= 3 && last == lead(&l[0]))
        }
    };
    let mut out = Vec::new();
    let (n, m) = (ours.len(), theirs.len());
    if n == m + 1 && droppable(ours) {
        out.push((ours[..n - 1].to_vec(), slots[..n - 1].to_vec(), theirs.to_vec()));
    }
    if m == n + 1 && droppable(theirs) {
        out.push((ours.to_vec(), slots.to_vec(), theirs[..m - 1].to_vec()));
    }
    out
}

/// Our row's template taken apart as [`parse`] takes the text: the `[f:text]` spans (a mnemonic's `R`, `40`, `U`;
/// an operand's `uns(`, `rnd(`, `T3 = ` and their closing parentheses) dropped, the halves at `::`, each half's
/// operand templates.
fn template_operands(syntax: &str) -> Vec<Vec<String>> {
    let mut plain = String::new();
    let mut depth = 0;
    for c in syntax.chars() {
        match c {
            '[' => depth += 1,
            ']' => depth -= 1,
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    plain
        .split("::")
        .map(|h| {
            let h = h.trim();
            let ops = h.split_once(char::is_whitespace).map_or("", |(_, o)| o);
            split_commas(ops)
        })
        .collect()
}

/// Our instruction against radare2's text of the same length: the parallel mark, the qualifier, each half's
/// mnemonic and operands (the module docs' rules).
pub(crate) fn compare_text(insn: &Insn, addr: u32, text: &str) -> Category {
    let c = compare_plain(insn, addr, text);
    if matches!(c, Category::Mnemonic | Category::Operands) && dual_fields(insn, addr, text) {
        Category::R2DualFields
    } else {
        c
    }
}

/// The rows whose opcode has two `DD` fields for the syntax's `ACx` and `ACy` (SPRU374G Table 6-1 pp. 6-7 to 6-9: the
/// dual MACs' `uuDD DDg%`, `FIRSADD`/`FIRSSUB`, `MACM`/`MASM :: MOV`, `LMS`, `SQDST`, `ABDST`), ours `d` then `b`.
const TWO_ACC: [&str; 17] = [
    "10000010 mmmmmmnn nnnn00cc uwddbbgr",
    "10000010 mmmmmmnn nnnn01cc uwddbbgr",
    "10000010 mmmmmmnn nnnn10cc uwddbbgr",
    "10000011 mmmmmmnn nnnn00cc uwddbbgr",
    "10000011 mmmmmmnn nnnn01cc uwddbbgr",
    "10000011 mmmmmmnn nnnn10cc uwddbbgr",
    "10000100 mmmmmmnn nnnn00cc uwddbbgr",
    "10000100 mmmmmmnn nnnn10cc uwddbbgr",
    "10000100 mmmmmmnn nnnn11cc uwddbbgr",
    "10000101 mmmmmmnn nnnn01cc uwddbbgr",
    "10000101 mmmmmmnn nnnn11cc ddx0bbUr",
    "10000101 mmmmmmnn nnnn11cc ddx1bbUr",
    "10000110 mmmmmmnn nnnnddbb 100xttUr",
    "10000110 mmmmmmnn nnnnddbb 101xttUr",
    "10000110 mmmmmmnn nnnnddbb 110xxxxr",
    "10000110 mmmmmmnn nnnnddbb 1110xxxr", // not-a-model-name: SPRU374G Table 6-1's bits, not a product
    "10000110 mmmmmmnn nnnnddbb 1111xxxr",
];

/// Whether radare2's text is our instruction read radare2's way ([`Category::R2DualFields`]): its two `DD` fields
/// exchanged (the first as `ACy`, the second as `ACx`), and in the dual MACs the `uu` bits as one a multiplication
/// (the first on both operands of the first — of the only one after `AMAR` —, the second on both of the second), where
/// ours reads the first `u` for `Xmem` and `Ymem` and the second for `Cmem`. Exact: our instruction is rebuilt with the
/// fields exchanged and no `uns`, compared with radare2's text without its `uns()`, and radare2's `uns()` must stand
/// where its reading puts them for our bits.
fn dual_fields(insn: &Insn, addr: u32, text: &str) -> bool {
    let Some(row) = insn.row() else {
        return false;
    };
    let two = TWO_ACC.contains(&row.bits);
    let dual = row.bits.ends_with("uwddbbgr") || row.bits.ends_with("uwxxddgr");
    if !two && !dual {
        return false;
    }
    let mut word = insn.word;
    let set = |w: &mut u64, letter: u8, v: u32| {
        let (pos, n) = ngfxe_isa_c55x::field::positions(row, letter);
        for i in 0..n {
            let bit = 63 - u32::from(pos[usize::from(i)]);
            *w = (*w & !(1 << bit)) | (u64::from((v >> (n - 1 - i)) & 1) << bit);
        }
    };
    if two {
        let (d, b) = (insn.field(b'd').map_or(0, |f| f.0), insn.field(b'b').map_or(0, |f| f.0));
        set(&mut word, b'd', b);
        set(&mut word, b'b', d);
    }
    let (u, w) = (insn.field(b'u').map_or(0, |f| f.0), insn.field(b'w').map_or(0, |f| f.0));
    if dual {
        set(&mut word, b'u', 0);
        set(&mut word, b'w', 0);
    }
    let mut bytes = word.to_be_bytes().to_vec();
    bytes.truncate(usize::from(insn.len));
    let swapped = decode(&bytes);
    if swapped.row().map(|r| r.bits) != Some(row.bits) {
        return false;
    }
    let r = parse(text);
    if dual {
        // radare2's uns(): per multiplication, on both of its operands, as its bits say
        let want: Vec<bool> = if r.halves.len() == 2 && row.bits.ends_with("uwddbbgr") {
            vec![u == 1, w == 1]
        } else {
            r.halves.iter().map(|_| u == 1).collect()
        };
        for (h, &uns) in r.halves.iter().zip(&want) {
            let ops: Vec<bool> = h.operands.iter().take(2).map(|o| o.starts_with("uns(")).collect();
            let is_mac = h.operands.len() >= 3;
            if is_mac && ops != [uns, uns] {
                return false;
            }
        }
    }
    let stripped = strip_uns(text);
    compare_plain(&swapped, addr, &stripped) == Category::Agree
}

/// radare2's text without its `uns(…)` wrappers.
fn strip_uns(text: &str) -> String {
    let mut s = text.to_owned();
    while let Some(at) = s.find("uns(") {
        let rest = &s[at + 4..];
        let mut depth = 1;
        let close = rest.char_indices().find_map(|(i, c)| {
            match c {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            (depth == 0).then_some(i)
        });
        let Some(close) = close else { break };
        s = format!("{}{}{}", &s[..at], &rest[..close], &rest[close + 1..]);
    }
    s
}

/// [`compare_text`] without the two-accumulator rows' second reading.
fn compare_plain(insn: &Insn, addr: u32, text: &str) -> Category {
    let o = parse(&ours(insn, addr));
    let r = parse(text);
    let ctx = Ctx { insn, addr };
    let Some(row) = insn.row() else {
        return Category::Mnemonic;
    };
    if o.halves.len() != r.halves.len() || o.halves.iter().zip(&r.halves).any(|(a, b)| a.mnemonic != b.mnemonic) {
        return Category::Mnemonic;
    }
    if misplaced(insn, &o, &r, ctx) {
        return Category::R2MisplacedRow;
    }
    let templates = template_operands(row.syntax);
    let mut verdict = Verdict::Same;
    for (i, (a, b)) in o.halves.iter().zip(&r.halves).enumerate() {
        let slots: Vec<Vec<Slot>> = match templates.get(i) {
            Some(t) if t.len() == a.operands.len() => t.iter().map(|t| slots(ctx, t)).collect(),
            _ => a.operands.iter().map(|_| Vec::new()).collect(),
        };
        match compare_operands(ctx, &a.operands, &slots, &b.operands) {
            Verdict::Same => {}
            Verdict::Different => return Category::Operands,
            v => verdict = v,
        }
    }
    // radare2 prints `reti` bare: no parallel mark for the enable bit, no suffix for a qualifier it takes
    // (`--synthetic`: every such sample)
    if row.syntax == "RETI"
        && r.halves.len() == 1
        && !r.parallel
        && r.qual.is_empty()
        && (o.parallel || !o.qual.is_empty())
    {
        return if o.parallel {
            Category::R2DropsParallel
        } else {
            Category::R2DropsQualifier
        };
    }
    if o.qual != r.qual {
        return if r.qual.is_empty() && o.parallel == r.parallel {
            Category::R2DropsQualifier
        } else {
            Category::Mnemonic
        };
    }
    if o.parallel != r.parallel {
        return Category::Operands;
    }
    match verdict {
        Verdict::Same => Category::Agree,
        Verdict::K23Bit7 => Category::R2K23Address,
        Verdict::Placeholder => Category::R2Placeholder,
        Verdict::Different => Category::Operands,
    }
}

/// The row radare2 misplaces: SPRU374G gives `MOV pair(HI(ACx)), dbl(Lmem)` and `MOV pair(LO(ACx)), dbl(Lmem)` the
/// head `0xEB` (`… xxSS 1110`, `… xxSS 1111`; Table 6-1 p. 6-13, pp. 5-285, 5-286), and `MOV dbl(Lmem), pair(TAx)`
/// `0xED … FDDD 111x` (p. 5-282). radare2 reads the `0xEB` encodings as invalid ([`Category::R2LacksRow`]) and
/// `0xED … 00SS 1110` — `pair(TAx)` with an accumulator's code — as `mov pair(hi(acS)), dbl(Lmem)` (`--synthetic`):
/// its table has the two rows under `0xED`. Exact: radare2's two operands are ours' swapped, with `hi()` around the
/// accumulator.
fn misplaced(insn: &Insn, o: &Text, r: &Text, ctx: Ctx<'_>) -> bool {
    let row = insn.row().map(|r| r.bits);
    let acc = insn.field(b'D').is_some_and(|(v, _)| v < 4);
    if row != Some("11101101 MMMMMMMM DDDD111x") || !acc {
        return false;
    }
    let (Some(a), Some(b)) = (o.halves.first(), r.halves.first()) else {
        return false;
    };
    let [mem, pair] = a.operands.as_slice() else {
        return false;
    };
    let [rpair, rmem] = b.operands.as_slice() else {
        return false;
    };
    let hi = pair.replacen("pair(", "pair(hi(", 1) + ")";
    b.mnemonic == "mov"
        && operand(&hi) == operand(rpair)
        && matches!(
            compare_operand(ctx, mem, &slots(ctx, "dbl({M})"), rmem),
            Verdict::Same | Verdict::K23Bit7
        )
}

/// Whether `insn`'s row is assigned but a field holds a code Table 6-2 reserves: a condition (`cond?`) or a swap code
/// (`SWAP ?`) (SPRU374G pp. 6-16, 6-17, 6-19).
fn reserved_field(insn: &Insn) -> bool {
    let cond = insn.field(b'C').is_some_and(|(v, _)| cond_text(v as u8).is_none());
    let swap = insn
        .field(b'z')
        .is_some_and(|(v, _)| !ngfxe_isa_c55x::operand::SWAPS.iter().any(|(c, _)| u32::from(*c) == v));
    cond || swap
}

/// The instruction's bytes with the bits its row reserves (`x`) cleared, as the assembler writes them; `None` when none
/// is set.
pub(crate) fn cleared(insn: &Insn, bytes: &[u8]) -> Option<Vec<u8>> {
    let row = insn.row()?;
    let mask = reserved_mask(row);
    if insn.word & mask == 0 {
        return None;
    }
    let mut out = bytes.get(..usize::from(insn.len))?.to_vec();
    for (i, b) in out.iter_mut().take(usize::from(row.len)).enumerate() {
        *b &= !((mask >> (56 - 8 * i)) as u8);
    }
    Some(out)
}

/// The row's reserved bits (`x`) as a mask over the opcode word (the first byte in bits 63..56).
pub(crate) fn reserved_mask(r: &ngfxe_isa_c55x::Row) -> u64 {
    let mut mask = 0u64;
    for (bit, c) in r.bits.bytes().filter(|&c| c != b' ').enumerate() {
        if c == b'x' {
            mask |= 1 << (63 - bit);
        }
    }
    mask
}

/// The comparison layer: `insn` (ours, at `addr`, its bytes from `bytes`) against radare2's reading of the same bytes,
/// `size` bytes spelled `text`. When the instruction sets bits its row reserves (`x`), `clear` is radare2's reading of
/// the same instruction with them cleared ([`cleared`]): a disagreement that goes with the bits is radare2's
/// ([`Category::R2ReservedBits`]: it decodes them, or refuses them), one that stays is the instruction's.
pub(crate) fn classify(
    insn: &Insn,
    bytes: &[u8],
    addr: u32,
    size: u32,
    text: &str,
    clear: Option<(u32, &str)>,
) -> Category {
    let c = classify_bytes(insn, bytes, addr, size, text);
    if c.known() && c != Category::R2Invalid {
        return c;
    }
    match (cleared(insn, bytes), clear) {
        (Some(b), Some((s, t))) => {
            let d = decode(&b);
            match classify_bytes(&d, &b, addr, s, t) {
                x if x.known() => Category::R2ReservedBits,
                x => x,
            }
        }
        _ => c,
    }
}

/// [`classify`] without the reserved bits' second reading.
fn classify_bytes(insn: &Insn, bytes: &[u8], addr: u32, size: u32, text: &str) -> Category {
    if text == CRASH {
        return Category::R2Crash;
    }
    let invalid = size == 0 || text.trim().to_ascii_lowercase().starts_with("invalid");
    let k = match insn.form {
        Form::Unknown(Unknown::Listed(..)) if invalid => return Category::BothUnknown,
        Form::Unknown(Unknown::Listed(..)) => return Category::R2DecodesStop,
        Form::Unknown(_) if invalid => return Category::BothUnknown,
        Form::Unknown(_) => return Category::R2DecodesUnassigned,
        Form::Known(k) => k,
    };
    let Some(row) = ROWS.get(k.row as usize) else {
        return Category::Length;
    };
    let len = u32::from(insn.len);
    if matches!(row.cite, Cite::Delta(_)) {
        return if !invalid && size == len && compare_text(insn, addr, text) == Category::Agree {
            Category::Agree
        } else {
            Category::R2Delta
        };
    }
    if invalid {
        return if R2_LACKS.contains(&row.bits) {
            Category::R2LacksRow
        } else if reserved_field(insn) {
            Category::ReservedField
        } else {
            Category::R2Invalid
        };
    }
    // radare2 takes the byte after the opcode — the extension's first — for a `.CR`/`.LR` qualifier when it has that
    // value, and counts it: its reading without that byte is compared, and a documented result is this gap's
    let r = parse(text);
    let ext_qual = bytes
        .get(usize::from(row.len))
        .and_then(|&b| Qual::of(b))
        .map(|q| match q {
            Qual::Cr => "cr",
            Qual::Lr => "lr",
            _ => "",
        });
    let ours_qual = parse(&ours(insn, addr)).qual;
    if k.ext_len > 0 && !r.qual.is_empty() && ext_qual == Some(r.qual.as_str()) && ours_qual != r.qual && size > 0 {
        let stripped = strip_qual(text, &r.qual);
        let c = by_length(insn, bytes, addr, size - 1, &stripped);
        return if c.known() { Category::R2QualifierInExtension } else { c };
    }
    by_length(insn, bytes, addr, size, text)
}

/// radare2's text without its `.cr`/`.lr` suffix (`mov.cr …`, `||.cr …`).
fn strip_qual(text: &str, q: &str) -> String {
    text.replacen(&format!(".{q}"), "", 1)
}

/// The comparison once the lengths are known: radare2 shorter by qualifier bytes it did not take, or the same length.
fn by_length(insn: &Insn, bytes: &[u8], addr: u32, size: u32, text: &str) -> Category {
    let Some(k) = insn.known() else {
        return Category::Length;
    };
    let len = u32::from(insn.len);
    let quals = u32::from(k.nquals);
    if size < len {
        let d = len - size;
        if d > quals {
            return Category::Length;
        }
        // radare2 stops before the last `d` qualifier bytes: the instruction without them must agree
        let Some(b) = bytes.get(..(len - d) as usize) else {
            return Category::Length;
        };
        let bare = decode(b);
        return match compare_text(&bare, addr, text) {
            Category::Agree if quals == 2 && d == 1 => Category::TwoQualifiers,
            Category::Agree => Category::R2Qualifier,
            Category::Mnemonic | Category::Operands => Category::Length,
            c => c,
        };
    }
    if size != len {
        return Category::Length;
    }
    compare_text(insn, addr, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(bytes: &[u8]) -> (Insn, Vec<u8>) {
        let mut b = bytes.to_vec();
        b.extend_from_slice(&[0x20; 8]);
        (decode(&b), b)
    }

    fn cat(bytes: &[u8], addr: u32, size: u32, text: &str) -> Category {
        let (i, b) = with(bytes);
        classify(&i, &b, addr, size, text, None)
    }

    #[test]
    fn texts_come_apart_the_same_way() {
        let a = parse("|| NOT.LR AR4, AR7");
        let b = parse("||.lr not ar4, ar7");
        assert_eq!(a, b);
        assert!(a.parallel && a.qual == "lr" && a.halves[0].mnemonic == "not");
        let c = parse("MAC *AR1+, uns(*CDP+), AC0 :: MAC *AR3+, *CDP+, AC1");
        assert_eq!(c.halves.len(), 2);
        assert_eq!(c.halves[0].operands, ["*ar1+", "uns(*cdp+)", "ac0"]);
        assert_eq!(parse("BSET #0Ah, ST1_55 ; INTM").halves[0].operands, ["#0ah", "st1_55"]);
        assert_eq!(
            parse("psh.lr ac2,*+ar0(0x9C0B)").halves[0].operands,
            ["ac2", "*+ar0(0x9c0b)"]
        );
    }

    #[test]
    fn numbers_are_values_and_names_stay_names() {
        assert_eq!(operand("#-0Bh"), ("N".into(), vec![-11]));
        assert_eq!(operand("-0xB"), ("N".into(), vec![-11]));
        assert_eq!(operand("*SP(#0Dh)"), operand("*sp(#Dh)"));
        assert_eq!(operand("*sp(#Dh)"), ("*sp(N)".into(), vec![13]));
        assert_eq!(operand("*abs16(#4ACEh)"), operand("abs16(0x4ACE)"));
        assert_eq!(operand("T3 = *AR5+"), operand("t3=*ar5+"));
        assert_eq!(operand("*(AR3 + T0B)"), ("*(ar3+t0b)".into(), vec![]));
        assert_eq!(operand("AC2 << #16"), ("ac2<<N".into(), vec![16]));
        assert_eq!(operand("001CD49h"), ("N".into(), vec![0x1_CD49]));
        assert_eq!(operand("dbl(*AR3)"), ("dbl(*ar3)".into(), vec![]));
    }

    #[test]
    fn rule_1_spelling() {
        // MOV *abs16(#1234h), AR2 (a synthetic encoding): radare2 writes `abs16(…)`
        assert_eq!(
            cat(&[0xAA, 0x11, 0x12, 0x34], 0x80_0000, 4, "mov abs16(0x1234), ar2"),
            Category::Agree
        );
        assert_eq!(
            cat(&[0xAA, 0x11, 0x12, 0x34], 0x80_0000, 4, "mov abs16(0x1235), ar2"),
            Category::Operands
        );
        // || NOT AR4, AR7 with .LR: radare2 puts the qualifier on the parallel mark
        assert_eq!(
            cat(&[0x37, 0xCF, 0x9C], 0x80_0000, 3, "||.lr not ar4, ar7"),
            Category::Agree
        );
        assert_eq!(
            cat(&[0x37, 0xCF, 0x9C], 0x80_0000, 3, "||.cr not ar4, ar7"),
            Category::Mnemonic
        );
        assert_eq!(
            cat(&[0x37, 0xCF, 0x9C], 0x80_0000, 3, "|| not ar4, ar7"),
            Category::R2DropsQualifier
        );
        assert_eq!(
            cat(&[0x37, 0xCF, 0x9C], 0x80_0000, 3, "||.lr not ar4, ar6"),
            Category::Operands
        );
    }

    #[test]
    fn rule_2_relative_labels_become_addresses() {
        // B L7 = +0x15 at 0x800100: ours 0800117h; radare2 prints the field
        assert_eq!(cat(&[0x4A, 0x15], 0x80_0100, 2, "b 0x15"), Category::Agree);
        assert_eq!(cat(&[0x4A, 0x15], 0x80_0100, 2, "b 0x16"), Category::Operands);
        // BCC L8 back by 9 (0xF7): a signed field
        assert_eq!(
            cat(&[0x04, 0x75, 0xF7], 0x80_0100, 3, "bcc 0xF7, !tc2"),
            Category::Agree
        );
        assert_eq!(
            cat(&[0x04, 0x75, 0xF7], 0x80_0100, 3, "bcc 0x1F7, !tc2"),
            Category::Operands
        );
        // B L16 back 0x133: radare2 prints 0xFECD
        assert_eq!(cat(&[0x06, 0xFE, 0xCD], 0x80_0100, 3, "b 0xFECD"), Category::Agree);
        // RPTBLOCAL l7 (unsigned): 0x88 is `1lllllll` with l = 8
        assert_eq!(cat(&[0x4A, 0x88], 0x80_0100, 2, "rptblocal 0x08"), Category::Agree);
        // a P24 target is absolute on both sides
        assert_eq!(
            cat(&[0x6A, 0x82, 0xAB, 0x36], 0x80_0100, 4, "b 0x82AB36"),
            Category::Agree
        );
    }

    #[test]
    fn rule_3_signed_fields_are_their_bits() {
        // AADD #-3, SP (K8)
        assert_eq!(cat(&[0x4E, 0xFD], 0x80_0000, 2, "aadd 0xFD, sp"), Category::Agree);
        assert_eq!(cat(&[0x4E, 0xFD], 0x80_0000, 2, "aadd 0xFFFD, sp"), Category::Operands);
        // MOV #-7B76h, AR5 (K16)
        assert_eq!(
            cat(&[0x76, 0x84, 0x8A, 0xD8], 0x80_0000, 4, "mov 0x848A, ar5"),
            Category::Agree
        );
        // SFTS AC2, #-3, AC2 (SHIFTW, six bits) and the optional ACy
        assert_eq!(
            cat(&[0x10, 0xA5, 0x3D], 0x80_0000, 3, "sfts ac2, 0x3D"),
            Category::Agree
        );
        assert_eq!(
            cat(&[0x10, 0xA5, 0x3D], 0x80_0000, 3, "sfts ac2, 0xFD"),
            Category::Operands
        );
        // AMAR *+AR4(#-3): the K16 offset of the memory operand
        assert_eq!(
            cat(&[0xB4, 0x8F, 0xFF, 0xFD], 0x80_0000, 4, "amar *+ar4(0xFFFD)"),
            Category::Agree
        );
        // an unsigned field is exact: AND #0FFF7h, *abs16(#1234h)
        assert_eq!(
            cat(
                &[0xF4, 0x11, 0xFF, 0xF7, 0x12, 0x34],
                0x80_0000,
                6,
                "and 0xFFF7, abs16(0x1234)"
            ),
            Category::Agree
        );
        assert_eq!(
            cat(
                &[0xF4, 0x11, 0xFF, 0xF7, 0x12, 0x34],
                0x80_0000,
                6,
                "and -0x9, abs16(0x1234)"
            ),
            Category::Operands
        );
    }

    #[test]
    fn rule_4_optional_operands() {
        // ADD *AR3+, AC0, AC0 (`ADD Smem, [src,] dst`): radare2 leaves src out
        assert_eq!(
            cat(&[0xD6, 0x63, 0x00], 0x80_0000, 3, "add *ar3+, ac0"),
            Category::Agree
        );
        // ADD *AR3+, AC1, AC0: src is not dst, so it cannot be left out
        assert_eq!(
            cat(&[0xD6, 0x63, 0x01], 0x80_0000, 3, "add *ar3+, ac0"),
            Category::Operands
        );
        assert_eq!(
            cat(&[0xD6, 0x63, 0x01], 0x80_0000, 3, "add *ar3+, ac1"),
            Category::Operands
        );
        // MAC AC0, T3, AC3 (`MAC[R] ACx, Tx, ACy[, ACy]`): radare2 prints the optional ACy
        assert_eq!(
            cat(&[0x56, 0xCC], 0x80_0000, 2, "mac ac0, t3, ac3, ac3"),
            Category::Agree
        );
        assert_eq!(
            cat(&[0x56, 0xCC], 0x80_0000, 2, "mac ac0, t3, ac3, ac0"),
            Category::Operands
        );
    }

    #[test]
    fn the_two_accumulator_rows_read_radare2s_way() {
        // SQDST *AR3-, *AR5, AC0, AC1 (synthetic): radare2 exchanges ACx and ACy
        let sq = [0x86, 0x6A, 0x81, 0xE0];
        assert_eq!(cat(&sq, 0x80_0000, 4, "sqdst *ar3-, *ar5, ac0, ac1"), Category::Agree);
        assert_eq!(
            cat(&sq, 0x80_0000, 4, "sqdst *ar3-, *ar5, ac1, ac0"),
            Category::R2DualFields
        );
        assert_eq!(
            cat(&sq, 0x80_0000, 4, "sqdst *ar3-, *ar5, ac1, ac2"),
            Category::Operands
        );
        assert_eq!(
            cat(&sq, 0x80_0000, 4, "sqdst *ar3-, *ar4, ac1, ac0"),
            Category::Operands
        );
        // MAC *AR0+, uns(*(CDP + T0)), AC1 :: MAC *AR4+, uns(*(CDP + T0)), AC3 (u 0, w 1): radare2 puts both uns() on
        // the second multiplication and exchanges the accumulators
        let dm = [0x83, 0x06, 0x13, 0x5C];
        assert_eq!(
            cat(
                &dm,
                0x80_0000,
                4,
                "mac *ar0+, *(cdp+t0), ac3 :: mac uns(*ar4+), uns(*(cdp+t0)), ac1"
            ),
            Category::R2DualFields
        );
        // uns() where radare2's own reading would not put them is a disagreement
        assert_eq!(
            cat(
                &dm,
                0x80_0000,
                4,
                "mac uns(*ar0+), *(cdp+t0), ac3 :: mac *ar4+, uns(*(cdp+t0)), ac1"
            ),
            Category::Operands
        );
        assert_eq!(
            cat(
                &dm,
                0x80_0000,
                4,
                "mac *ar0+, *(cdp+t0), ac1 :: mac uns(*ar4+), uns(*(cdp+t0)), ac3"
            ),
            Category::Operands
        );
        // MOV dbl(*(#3B068Fh)), pair(AC2) (synthetic): radare2 reads the `0xEB` row it misplaces, and its k23 address
        assert_eq!(
            cat(
                &[0xED, 0x31, 0x2E, 0x3B, 0x06, 0x8F],
                0x80_0000,
                6,
                "mov pair(hi(ac2)), dbl(*(0x3B060F))"
            ),
            Category::R2MisplacedRow
        );
        assert_eq!(
            cat(
                &[0xED, 0x31, 0x2E, 0x3B, 0x06, 0x8F],
                0x80_0000,
                6,
                "mov pair(hi(ac3)), dbl(*(0x3B060F))"
            ),
            Category::Operands
        );
        // AMAR *AR5- :: MPYR … (one accumulator; radare2's uns() from the first bit)
        let am = [0x82, 0xA8, 0x3F, 0x49];
        assert_eq!(
            cat(&am, 0x80_0000, 4, "amar *ar5- :: mpyr *(ar0 + t0), *(cdp+t0), ac2"),
            Category::R2DualFields
        );
        assert_eq!(
            cat(&am, 0x80_0000, 4, "amar *ar5- :: mpyr *(ar0 + t0), *(cdp+t0), ac3"),
            Category::Operands
        );
    }

    #[test]
    fn rule_5_placeholders_and_the_documented_gaps() {
        // BTST *SP(#8), AR1, TC1: radare2 prints `Baddr`
        assert_eq!(
            cat(&[0xEC, 0x10, 0x98], 0x80_0000, 3, "btst Baddr, ar1, tc1"),
            Category::R2Placeholder
        );
        assert_eq!(
            cat(&[0xEC, 0x10, 0x98], 0x80_0000, 3, "btst Baddr, ar2, tc1"),
            Category::Operands
        );
        // a qualifier radare2 does not take: PSH mmap(@CDP) read without it
        assert_eq!(
            cat(&[0xB5, 0x4E, 0x98], 0x80_0000, 2, "psh *sp(#27h)"),
            Category::R2Qualifier
        );
        assert_eq!(
            cat(&[0xB5, 0x4E, 0x98], 0x80_0000, 2, "psh *sp(#28h)"),
            Category::Length
        );
        // the extension's first byte taken for .CR: MOV *abs16(#9D12h), AR1
        assert_eq!(
            cat(&[0xA9, 0x11, 0x9D, 0x12], 0x80_0000, 5, "mov.cr abs16(0x9D12), ar1"),
            Category::R2QualifierInExtension
        );
        // *(#k23) with bit 7 of the last byte set: radare2 drops it
        assert_eq!(
            cat(&[0xA9, 0x31, 0x12, 0x34, 0xC7], 0x80_0000, 5, "mov *(0x123447), ar1"),
            Category::R2K23Address
        );
        assert_eq!(
            cat(&[0xA9, 0x31, 0x12, 0x34, 0xC7], 0x80_0000, 5, "mov *(0x1234C7), ar1"),
            Category::Agree
        );
        assert_eq!(
            cat(&[0xA9, 0x31, 0x12, 0x34, 0xC7], 0x80_0000, 5, "mov *(0x123446), ar1"),
            Category::Operands
        );
        // and with the extension's top bit set, which ours discards and radare2 keeps
        assert_eq!(
            cat(&[0xA9, 0x31, 0x92, 0x34, 0x56], 0x80_0000, 5, "mov *(0x923456), ar1"),
            Category::R2K23Address
        );
        assert_eq!(
            cat(&[0xA9, 0x31, 0x92, 0x34, 0x56], 0x80_0000, 5, "mov *(0x123456), ar1"),
            Category::Agree
        );
        // a reserved condition, a row radare2 lacks, a crash
        assert_eq!(cat(&[0x9E, 0x6C], 0x80_0000, 1, "invalid"), Category::ReservedField);
        assert_eq!(cat(&[0xEB, 0x03, 0x0E], 0x80_0000, 1, "invalid"), Category::R2LacksRow);
        assert_eq!(cat(&[0x20], 0x80_0000, 0, CRASH), Category::R2Crash);
        // two qualifiers, radare2 taking one
        assert_eq!(
            cat(&[0x9F, 0x7B, 0x9D, 0x9C], 0x80_0000, 3, "xcc.cr !tc1 | !tc2"),
            Category::TwoQualifiers
        );
    }
}
