// SPDX-License-Identifier: MPL-2.0

//! A template assembler: TI's mnemonic syntax (SPRU374G) to bytes, through `ngfxe-isa-c55x`'s table and encoder, so a
//! vector is TI's own text, never a hand-encoded row.
//!
//! Each of Table 6-1's instruction rows (revision 2's: no Lead3 row is a candidate) has a syntax template
//! (`MPYM[r:R][g:40] [U:T3 = ][u:uns(]{m}[u:)], …`), matched against the text token by token: a literal must be there
//! (words without regard to case, numbers by value), `{f}` parses an operand of field `f`'s kind, `[f:text]` is
//! present (field `f` = 1) or absent (`f` = 0). A flag attached to a mnemonic (`MPYR`, `MACMRZ`, `MOV40`) is matched
//! letter by letter. A field that appears twice must parse to one value. Of the matching rows, the one with the
//! shortest encoding wins (TI's assembler picks the short forms: `MOV #3, AC0` is `MOV k4`, `MOV #248, AC0` is
//! `MOV K16`), the first in table order on a tie, unless the vector names the form ([`crate::worked::Vector::form`]).
//!
//! Operands follow SPRU374G Table 6-2 and SPRU371F ch. 6: registers by name; `#k` constants, decimal or TI hex
//! (`0FC0h`, `FFFFh`), a signed field taking its signed range (a 16-bit one its bit patterns too: `#FFFFh` is −1), an
//! MMR name where an address goes (`*abs16(#AR2)`, `mmap(@AC0L)`); every single-memory-operand form with its extension
//! and its `mmap()`/`port()` qualifier; `@Daddr` relative to `.dp` ([`direct`]); `Xmem`/`Ymem`, `Cmem`, conditions,
//! `TCx`, `CARRY`, `TRNx`, shifts, swap codes; labels from the vector's symbols, a relative one counted from the
//! bundle's end. Two spellings of TI's own syntax are rewritten before matching: a status bit's name in `BSET`/`BCLR`
//! (`BSET CARRY`, `BCLR AR2LC, ST2_55`: SPRU374G pp. 5-103, 5-113) and the label of `XCC [label, ]cond`, which is the
//! assembler's and not encoded. Anything else is refused with a reason.

use std::collections::BTreeMap;

use ngfxe_isa_c55x::encode::encode;
use ngfxe_isa_c55x::field::{Kind, kind_of, positions};
use ngfxe_isa_c55x::mmr::MMRS;
use ngfxe_isa_c55x::operand::{REGS, SWAPS, XREGS, mem_ext};
use ngfxe_isa_c55x::table::{Cite, Qual, ROWS, Role};

// ---- tokens --------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tok {
    Word(String),
    Num(String),
    P(&'static str),
}

const PUNCT: [&str; 25] = [
    "::", "||", "<<", ">>", "==", "!=", "<=", ">=", "#", "*", "(", ")", ",", "+", "-", "@", "<", ">", "!", "&", "|",
    "^", "=", ":", ".",
];

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let b = s.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            out.push(Tok::Word(s[st..i].to_owned()));
        } else if c.is_ascii_digit() {
            let st = i;
            while i < b.len() && b[i].is_ascii_alphanumeric() {
                i += 1;
            }
            out.push(Tok::Num(s[st..i].to_owned()));
        } else if let Some(p) = PUNCT.iter().find(|p| s[i..].starts_with(**p)) {
            out.push(Tok::P(p));
            i += p.len();
        } else {
            return Err(format!("unexpected character {:?} in {s:?}", c as char));
        }
    }
    Ok(out)
}

/// A number in TI's notation: decimal, or hex with an `h` suffix (`0FC0h`, `FFFFh`).
fn number(t: &str) -> Option<i64> {
    if let Some(h) = t.strip_suffix(['h', 'H']) {
        if !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit()) {
            return i64::from_str_radix(h, 16).ok();
        }
        return None;
    }
    if let Some(h) = t.strip_prefix("0x") {
        return i64::from_str_radix(h, 16).ok();
    }
    if t.bytes().all(|c| c.is_ascii_digit()) {
        return t.parse().ok();
    }
    None
}

fn tok_num(t: &Tok) -> Option<i64> {
    match t {
        Tok::Num(s) | Tok::Word(s) => number(s),
        Tok::P(_) => None,
    }
}

fn is_word(t: Option<&Tok>, w: &str) -> bool {
    matches!(t, Some(Tok::Word(s)) if s.eq_ignore_ascii_case(w))
}

fn is_p(t: Option<&Tok>, p: &str) -> bool {
    matches!(t, Some(Tok::P(q)) if *q == p)
}

// ---- templates -----------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum WPart {
    Lit(String),
    Opt(u8, String),
}

#[derive(Clone, Debug)]
enum Item {
    /// One input word, letter by letter, with optional flag texts attached (`MPY[r:R][g:40]`).
    Word(Vec<WPart>),
    /// A literal token.
    Lit(Tok),
    /// An operand: the field's letter and how (`neg`, `imm`, or empty).
    Field(u8, String),
    /// Tokens present when the one-bit field is 1 (`[u:uns(]`, `[U:T3 = ]`).
    Opt(u8, Vec<Item>),
}

fn compile(t: &str) -> Vec<Item> {
    let b = t.as_bytes();
    let mut items: Vec<Item> = Vec::new();
    let mut word: Option<Vec<WPart>> = None;
    let mut i = 0;
    let flush = |items: &mut Vec<Item>, word: &mut Option<Vec<WPart>>| {
        if let Some(w) = word.take() {
            items.push(Item::Word(w));
        }
    };
    while i < b.len() {
        let c = b[i];
        if c == b'{' {
            flush(&mut items, &mut word);
            let end = t[i..].find('}').map_or(b.len(), |e| i + e);
            let spec = &t[i + 1..end];
            let (l, how) = spec.split_once(':').unwrap_or((spec, ""));
            items.push(Item::Field(l.as_bytes()[0], how.to_owned()));
            i = end + 1;
        } else if c == b'[' {
            let end = t[i..].find(']').map_or(b.len(), |e| i + e);
            let spec = &t[i + 1..end];
            let (l, text) = spec.split_once(':').unwrap_or((spec, ""));
            let letter = l.as_bytes()[0];
            let alnum = !text.is_empty() && text.bytes().all(|x| x.is_ascii_alphanumeric());
            let before = i > 0 && b[i - 1].is_ascii_alphanumeric() || (i > 0 && b[i - 1] == b']' && word.is_some());
            let after = b.get(end + 1).is_some_and(u8::is_ascii_alphanumeric);
            if alnum && (before || after) {
                word.get_or_insert_with(Vec::new)
                    .push(WPart::Opt(letter, text.to_owned()));
            } else {
                flush(&mut items, &mut word);
                items.push(Item::Opt(letter, compile(text)));
            }
            i = end + 1;
        } else if c.is_ascii_alphanumeric() || c == b'_' {
            // a word, or a number when it starts with a digit outside a word
            if word.is_none() && c.is_ascii_digit() {
                let st = i;
                while i < b.len() && b[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                items.push(Item::Lit(Tok::Num(t[st..i].to_owned())));
                continue;
            }
            let st = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let w = word.get_or_insert_with(Vec::new);
            match w.last_mut() {
                Some(WPart::Lit(s)) => s.push_str(&t[st..i]),
                _ => w.push(WPart::Lit(t[st..i].to_owned())),
            }
        } else if c.is_ascii_whitespace() {
            flush(&mut items, &mut word);
            i += 1;
        } else {
            flush(&mut items, &mut word);
            let p = PUNCT.iter().find(|p| t[i..].starts_with(**p)).copied();
            match p {
                Some(p) => {
                    items.push(Item::Lit(Tok::P(p)));
                    i += p.len();
                }
                None => i += 1,
            }
        }
    }
    flush(&mut items, &mut word);
    items
}

// ---- matching ------------------------------------------------------------------------------------------------------

/// The single memory operand as parsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
struct MemOp {
    byte: u8,
    ext: Option<u32>,
    mmap: bool,
    port: bool,
}

#[derive(Clone, Debug, Default)]
struct State {
    fields: BTreeMap<u8, u32>,
    /// A label field's target (program address), resolved to an offset once the size is known.
    labels: BTreeMap<u8, u32>,
    mem: Option<MemOp>,
}

/// The symbols a vector gives: labels and `.dp`.
#[derive(Clone, Copy, Debug)]
pub struct Ctx<'a> {
    pub symbols: &'a [(&'a str, u32)],
}

impl Ctx<'_> {
    fn label(&self, s: &str) -> Option<u32> {
        self.symbols
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(s))
            .map(|x| x.1)
    }

    fn dp(&self) -> u32 {
        self.label(".dp").unwrap_or(0)
    }
}

fn set(st: &mut State, l: u8, v: u32) -> bool {
    match st.fields.get(&l) {
        Some(&old) => old == v,
        None => {
            st.fields.insert(l, v);
            true
        }
    }
}

fn match_word(parts: &[WPart], s: &str, st: &State) -> Vec<State> {
    fn go(parts: &[WPart], s: &str, st: State, out: &mut Vec<State>) {
        let Some((p, rest)) = parts.split_first() else {
            if s.is_empty() {
                out.push(st);
            }
            return;
        };
        match p {
            WPart::Lit(l) => {
                if s.len() >= l.len() && s[..l.len()].eq_ignore_ascii_case(l) {
                    go(rest, &s[l.len()..], st, out);
                }
            }
            WPart::Opt(f, text) => {
                let present = s.len() >= text.len() && s[..text.len()].eq_ignore_ascii_case(text);
                if present {
                    let mut st1 = st.clone();
                    if set(&mut st1, *f, 1) {
                        go(rest, &s[text.len()..], st1, out);
                    }
                }
                let mut st0 = st;
                if set(&mut st0, *f, 0) {
                    go(rest, s, st0, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    go(parts, s, st.clone(), &mut out);
    out
}

/// Matches `items` against `toks`: every complete match's state.
fn m(items: &[Item], toks: &[Tok], st: State, ctx: &Ctx<'_>, out: &mut Vec<State>) {
    let Some((it, rest)) = items.split_first() else {
        if toks.is_empty() {
            out.push(st);
        }
        return;
    };
    match it {
        Item::Word(parts) => {
            if let Some(Tok::Word(w)) = toks.first() {
                for s1 in match_word(parts, w, &st) {
                    m(rest, &toks[1..], s1, ctx, out);
                }
            }
        }
        Item::Lit(t) => {
            let ok = match (t, toks.first()) {
                (Tok::P(a), Some(Tok::P(b))) => a == b,
                (Tok::Num(a), Some(b)) => number(a).is_some() && number(a) == tok_num(b),
                (Tok::Word(a), Some(Tok::Word(b))) => a.eq_ignore_ascii_case(b),
                _ => false,
            };
            if ok {
                m(rest, &toks[1..], st, ctx, out);
            }
        }
        Item::Opt(f, sub) => {
            // present: the sub-items, then the rest
            let mut st1 = st.clone();
            if set(&mut st1, *f, 1) {
                let mut seq: Vec<Item> = sub.clone();
                seq.extend_from_slice(rest);
                m(&seq, toks, st1, ctx, out);
            }
            let mut st0 = st;
            if set(&mut st0, *f, 0) {
                m(rest, toks, st0, ctx, out);
            }
        }
        Item::Field(l, how) => {
            let mut st1 = st;
            if let Some(n) = field(*l, how, toks, &mut st1, ctx) {
                m(rest, &toks[n..], st1, ctx, out);
            }
        }
    }
}

/// Parses `#`-constant: its value (signed), tokens used.
fn constant(toks: &[Tok], neg_required: bool) -> Option<(i64, usize)> {
    if !is_p(toks.first(), "#") {
        return None;
    }
    let (neg, at) = if is_p(toks.get(1), "-") { (true, 2) } else { (false, 1) };
    if neg_required && !neg {
        return None;
    }
    let v = tok_num(toks.get(at)?)?;
    Some((if neg { -v } else { v }, at + 1))
}

fn reg_index(names: &[&str], t: Option<&Tok>) -> Option<u32> {
    match t {
        Some(Tok::Word(w)) => names.iter().position(|n| n.eq_ignore_ascii_case(w)).map(|i| i as u32),
        _ => None,
    }
}

/// Parses field `l` at the start of `toks`: tokens used.
fn field(l: u8, how: &str, toks: &[Tok], st: &mut State, ctx: &Ctx<'_>) -> Option<usize> {
    let kind = kind_of(l)?;
    match (kind, how) {
        (_, "neg") => {
            let (v, n) = constant(toks, true)?;
            (set(st, l, (-v) as u32)).then_some(n)
        }
        (_, "imm") => {
            let (v, n) = constant(toks, false)?;
            (v >= 0 && set(st, l, v as u32)).then_some(n)
        }
        (Kind::Reg, _) => {
            let v = reg_index(&REGS, toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::XReg, _) => {
            let v = reg_index(&XREGS, toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::Acc, _) => {
            let v = reg_index(&["AC0", "AC1", "AC2", "AC3"], toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::Temp, _) => {
            let v = reg_index(&["T0", "T1", "T2", "T3"], toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::Tc, _) => {
            let v = reg_index(&["TC1", "TC2"], toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::BitSel, _) => {
            let v = reg_index(&["CARRY", "TC2"], toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::Trn, _) => {
            let v = reg_index(&["TRN0", "TRN1"], toks.first())?;
            set(st, l, v).then_some(1)
        }
        (Kind::Relop, _) => {
            let v = match toks.first()? {
                Tok::P("==") => 0,
                Tok::P("<") => 1,
                Tok::P(">=") => 2,
                Tok::P("!=") => 3,
                _ => return None,
            };
            set(st, l, v).then_some(1)
        }
        (Kind::Unsigned | Kind::Signed | Kind::ShiftW | Kind::ShiftCount, _) if is_p(toks.first(), "#") => {
            // a constant (an MMR name where an address goes, `#AR2`), kept signed: the row's width checks its range
            let (v, n) = konst(toks)?;
            set(st, l, v as i32 as u32).then_some(n)
        }
        (Kind::Unsigned, _) => {
            // a status bit's name is rewritten before matching; nothing else is a bare constant
            None
        }
        (Kind::RelSigned | Kind::RelUnsigned | Kind::AbsProgram, _) => {
            // a label, or an absolute program address
            let t = toks.first()?;
            let target = match t {
                Tok::Word(w) => ctx.label(w).or_else(|| number(w).map(|v| v as u32))?,
                Tok::Num(s) => number(s)? as u32,
                Tok::P(_) => return None,
            };
            st.labels.insert(l, target);
            Some(1)
        }
        (Kind::AbsData, _) => {
            // *(#k16)
            if !(is_p(toks.first(), "*") && is_p(toks.get(1), "(")) {
                return None;
            }
            let (v, n) = constant(&toks[2..], false)?;
            if !is_p(toks.get(2 + n), ")") {
                return None;
            }
            set(st, l, v as u32).then_some(n + 3)
        }
        (Kind::Mem, _) => {
            let (op, n) = mem_operand(toks, ctx)?;
            if st.mem.is_some() {
                return None;
            }
            st.mem = Some(op);
            set(st, l, u32::from(op.byte)).then_some(n)
        }
        (Kind::DualMem, _) => {
            let (v, n) = dual(toks)?;
            set(st, l, v).then_some(n)
        }
        (Kind::CoefMem, _) => {
            let (v, n) = coef(toks)?;
            set(st, l, v).then_some(n)
        }
        (Kind::Cond, _) => {
            let (v, n) = cond(toks)?;
            set(st, l, v).then_some(n)
        }
        (Kind::Swap, _) => {
            let (v, n) = swap(toks)?;
            set(st, l, v).then_some(n)
        }
        (Kind::Signed | Kind::ShiftW | Kind::ShiftCount | Kind::Flag | Kind::Ignored, _) => None,
    }
}

fn ar_n(t: Option<&Tok>) -> Option<u8> {
    match t {
        Some(Tok::Word(w)) if w.len() == 3 && w[..2].eq_ignore_ascii_case("AR") => {
            let d = w.as_bytes()[2];
            (b'0'..=b'7').contains(&d).then_some(d - b'0')
        }
        _ => None,
    }
}

/// `T0`, or `AR0` spelled for it in the C54x-compatible mode (Table 6-2 note).
fn is_t0(t: Option<&Tok>) -> bool {
    is_word(t, "T0") || is_word(t, "AR0")
}

/// A single memory operand (SPRU374G Table 6-2): its byte, extension and qualifiers; tokens used.
fn mem_operand(toks: &[Tok], ctx: &Ctx<'_>) -> Option<(MemOp, usize)> {
    // port(...) and mmap(...) wrap an operand
    if is_word(toks.first(), "port") && is_p(toks.get(1), "(") {
        // port(#k16) is its own operand form; port(Smem) a qualifier
        if is_p(toks.get(2), "#") {
            let (v, n) = constant(&toks[2..], false)?;
            if !is_p(toks.get(2 + n), ")") || !(0..=0xFFFF).contains(&v) {
                return None;
            }
            return Some((
                MemOp {
                    byte: 0x51,
                    ext: Some(v as u32),
                    ..MemOp::default()
                },
                n + 3,
            ));
        }
        let (mut op, n) = mem_operand(&toks[2..], ctx)?;
        if !is_p(toks.get(2 + n), ")") {
            return None;
        }
        op.port = true;
        return Some((op, n + 3));
    }
    if is_word(toks.first(), "mmap") && is_p(toks.get(1), "(") && is_p(toks.get(2), "@") {
        let (d, n) = direct(&toks[3..], ctx, true)?;
        if !is_p(toks.get(3 + n), ")") {
            return None;
        }
        return Some((
            MemOp {
                byte: d << 1,
                mmap: true,
                ..MemOp::default()
            },
            n + 4,
        ));
    }
    if is_p(toks.first(), "@") {
        let (d, n) = direct(&toks[1..], ctx, false)?;
        return Some((
            MemOp {
                byte: d << 1,
                ..MemOp::default()
            },
            n + 1,
        ));
    }
    if !is_p(toks.first(), "*") {
        return None;
    }
    let t = &toks[1..];
    let op = |byte: u8, ext: Option<u32>, n: usize| {
        Some((
            MemOp {
                byte,
                ext,
                ..MemOp::default()
            },
            n + 1,
        ))
    };
    // *abs16(#k16), *(#k23), *SP(offset)
    if is_word(t.first(), "abs16") && is_p(t.get(1), "(") {
        let (v, n) = konst(&t[2..])?;
        if !is_p(t.get(2 + n), ")") || !(0..=0xFFFF).contains(&v) {
            return None;
        }
        return op(0x11, Some(v as u32), n + 3);
    }
    if is_p(t.first(), "(") && is_p(t.get(1), "#") {
        let (v, n) = konst(&t[1..])?;
        if !is_p(t.get(1 + n), ")") || !(0..=0x7F_FFFF).contains(&v) {
            return None;
        }
        return op(0x31, Some(v as u32), n + 2);
    }
    if is_word(t.first(), "SP") && is_p(t.get(1), "(") {
        // *SP(offset): the direct form with CPL = 1 (SPRU371F Table 6-14 writes `*SP(5)`)
        let (v, n) = match konst(&t[2..]) {
            Some(x) => x,
            None => (tok_num(t.get(2)?)?, 1),
        };
        if !is_p(t.get(2 + n), ")") || !(0..=0x7F).contains(&v) {
            return None;
        }
        return op((v as u8) << 1, None, n + 3);
    }
    // *CDP forms
    if is_word(t.first(), "CDP") {
        if is_p(t.get(1), "+") {
            return op(0x91, None, 2);
        }
        if is_p(t.get(1), "-") {
            return op(0xB1, None, 2);
        }
        if is_p(t.get(1), "(") {
            let (v, n) = konst(&t[2..])?;
            if !is_p(t.get(2 + n), ")") {
                return None;
            }
            return op(0xD1, Some(k16(v)?), n + 3);
        }
        return op(0x71, None, 1);
    }
    if is_p(t.first(), "+") && is_word(t.get(1), "CDP") && is_p(t.get(2), "(") {
        let (v, n) = konst(&t[3..])?;
        if !is_p(t.get(3 + n), ")") {
            return None;
        }
        return op(0xF1, Some(k16(v)?), n + 4);
    }
    let ar = |n: u8, code: u8| (n << 5) | (code << 1) | 1;
    // *+ARn, *-ARn, *+ARn(#K16)
    if (is_p(t.first(), "+") || is_p(t.first(), "-"))
        && let Some(n) = ar_n(t.get(1))
    {
        let plus = is_p(t.first(), "+");
        if plus && is_p(t.get(2), "(") {
            let (v, k) = konst(&t[3..])?;
            if !is_p(t.get(3 + k), ")") {
                return None;
            }
            return op(ar(n, 0b0111), Some(k16(v)?), k + 4);
        }
        return op(ar(n, if plus { 0b1100 } else { 0b1101 }), None, 2);
    }
    // *(ARn ± T0/T1/T0B)
    if is_p(t.first(), "(")
        && let Some(n) = ar_n(t.get(1))
    {
        let plus = is_p(t.get(2), "+");
        if !(plus || is_p(t.get(2), "-")) || !is_p(t.get(4), ")") {
            return None;
        }
        let code = if is_t0(t.get(3)) {
            if plus { 0b0011 } else { 0b0100 }
        } else if is_word(t.get(3), "T1") {
            if plus { 0b1001 } else { 0b1010 }
        } else if is_word(t.get(3), "T0B") {
            if plus { 0b1110 } else { 0b1111 }
        } else {
            return None;
        };
        return op(ar(n, code), None, 5);
    }
    // *ARn, *ARn+, *ARn-, *ARn(T0), *ARn(T1), *ARn(#K16), *ARn(short(#k3))
    let n = ar_n(t.first())?;
    if is_p(t.get(1), "+") {
        return op(ar(n, 0b0001), None, 2);
    }
    if is_p(t.get(1), "-") {
        return op(ar(n, 0b0010), None, 2);
    }
    if is_p(t.get(1), "(") {
        if is_t0(t.get(2)) && is_p(t.get(3), ")") {
            return op(ar(n, 0b0101), None, 4);
        }
        if is_word(t.get(2), "T1") && is_p(t.get(3), ")") {
            return op(ar(n, 0b1011), None, 4);
        }
        if is_word(t.get(2), "short") && is_p(t.get(3), "(") {
            let (v, k) = constant(&t[4..], false)?;
            if !(1..=7).contains(&v) || !is_p(t.get(4 + k), ")") || !is_p(t.get(5 + k), ")") {
                return None;
            }
            return op(ar(n, 0b1000 | v as u8), None, k + 6);
        }
        let (v, k) = konst(&t[2..])?;
        if !is_p(t.get(2 + k), ")") {
            return None;
        }
        return op(ar(n, 0b0110), Some(k16(v)?), k + 3);
    }
    op(ar(n, 0), None, 1)
}

/// `#value` or `#MMR`: the value, tokens used.
fn konst(toks: &[Tok]) -> Option<(i64, usize)> {
    if let Some(x) = constant(toks, false) {
        return Some(x);
    }
    if !is_p(toks.first(), "#") {
        return None;
    }
    let Some(Tok::Word(w)) = toks.get(1) else { return None };
    let a = MMRS.iter().find(|r| r.name.eq_ignore_ascii_case(w))?.addr;
    Some((i64::from(a), 2))
}

/// A 16-bit offset: −32768…65535 as its bit pattern.
fn k16(v: i64) -> Option<u32> {
    (-0x8000..=0xFFFF).contains(&v).then_some((v as u32) & 0xFFFF)
}

/// `@Daddr` (after the `@`): the 7-bit offset; with `mmap`, `Daddr & 7Fh`, else `(Daddr − .dp) & 7Fh` (SPRU371F
/// §6.3.1.1). `@#n` reads as `@n` (SPRU374G §1.4.2 rule 2: a dma needs no leading `#`) \[S\]; an MMR name gives its
/// address.
fn direct(toks: &[Tok], ctx: &Ctx<'_>, mmap: bool) -> Option<(u8, usize)> {
    let (v, n) = if is_p(toks.first(), "#") {
        (tok_num(toks.get(1)?)?, 2)
    } else {
        match toks.first()? {
            Tok::Word(w) => match number(w) {
                Some(v) => (v, 1),
                None => (i64::from(MMRS.iter().find(|r| r.name.eq_ignore_ascii_case(w))?.addr), 1),
            },
            Tok::Num(s) => (number(s)?, 1),
            Tok::P(_) => return None,
        }
    };
    let off = if mmap { v } else { v - i64::from(ctx.dp()) };
    Some(((off & 0x7F) as u8, n))
}

/// `Xmem`/`Ymem` (Table 6-2 pp. 6-20/6-21): `XXX MMM`.
fn dual(toks: &[Tok]) -> Option<(u32, usize)> {
    if !is_p(toks.first(), "*") {
        return None;
    }
    let t = &toks[1..];
    if is_p(t.first(), "(")
        && let Some(n) = ar_n(t.get(1))
    {
        let plus = is_p(t.get(2), "+");
        if !(plus || is_p(t.get(2), "-")) || !is_p(t.get(4), ")") {
            return None;
        }
        let mmm = if is_t0(t.get(3)) {
            if plus { 3 } else { 5 }
        } else if is_word(t.get(3), "T1") {
            if plus { 4 } else { 6 }
        } else {
            return None;
        };
        return Some((u32::from(n) << 3 | mmm, 6));
    }
    let n = u32::from(ar_n(t.first())?);
    if is_p(t.get(1), "+") {
        return Some((n << 3 | 1, 3));
    }
    if is_p(t.get(1), "-") {
        return Some((n << 3 | 2, 3));
    }
    if is_p(t.get(1), "(") && is_t0(t.get(2)) && is_p(t.get(3), ")") {
        return Some((n << 3 | 7, 5));
    }
    Some((n << 3, 2))
}

/// `Cmem` (Table 6-2 p. 6-20): `*CDP`, `*CDP+`, `*CDP-`, `*(CDP + T0)`.
fn coef(toks: &[Tok]) -> Option<(u32, usize)> {
    if !is_p(toks.first(), "*") {
        return None;
    }
    let t = &toks[1..];
    if is_p(t.first(), "(") && is_word(t.get(1), "CDP") && is_p(t.get(2), "+") && is_t0(t.get(3)) && is_p(t.get(4), ")")
    {
        return Some((3, 6));
    }
    if !is_word(t.first(), "CDP") {
        return None;
    }
    if is_p(t.get(1), "+") {
        return Some((1, 3));
    }
    if is_p(t.get(1), "-") {
        return Some((2, 3));
    }
    Some((0, 2))
}

/// A condition (Table 6-2 pp. 6-16/6-17, SPRU374G Table 1-3): its seven-bit code, tokens used.
fn cond(toks: &[Tok]) -> Option<(u32, usize)> {
    // src RELOP #0
    if let Some(r) = reg_index(&REGS, toks.first()) {
        let g = match toks.get(1)? {
            Tok::P("==") => 0,
            Tok::P("!=") => 1,
            Tok::P("<") => 2,
            Tok::P("<=") => 3,
            Tok::P(">") => 4,
            Tok::P(">=") => 5,
            _ => return None,
        };
        let (v, n) = constant(&toks[2..], false)?;
        if v != 0 {
            return None;
        }
        return Some((g << 4 | r, 2 + n));
    }
    // [!]overflow(ACx)
    let (neg, at) = if is_p(toks.first(), "!") { (true, 1) } else { (false, 0) };
    if is_word(toks.get(at), "overflow") {
        if !is_p(toks.get(at + 1), "(") || !is_p(toks.get(at + 3), ")") {
            return None;
        }
        let a = reg_index(&["AC0", "AC1", "AC2", "AC3"], toks.get(at + 2))?;
        return Some((if neg { 0x70 } else { 0x60 } | a, at + 4));
    }
    // TC1, TC2, CARRY and their negations; two TCs combined
    let one = |t: &[Tok]| -> Option<(bool, u32, usize)> {
        let (neg, at) = if is_p(t.first(), "!") { (true, 1) } else { (false, 0) };
        let v = reg_index(&["TC1", "TC2", "CARRY"], t.get(at))?;
        Some((neg, v, at + 1))
    };
    let (n1, a, k1) = one(toks)?;
    let op = match toks.get(k1) {
        Some(Tok::P(p @ ("&" | "|" | "^"))) => Some(*p),
        _ => None,
    };
    let Some(op) = op else {
        return Some((if n1 { 0x74 } else { 0x64 } + a, k1));
    };
    let (n2, b, k2) = one(&toks[k1 + 1..])?;
    if a != 0 || b != 1 {
        return None;
    }
    let low = u32::from(n1) << 1 | u32::from(n2);
    let code = match op {
        "&" => 0x68 | low,
        "|" => 0x78 | low,
        _ => 0x7C | low,
    };
    Some((code, k1 + 1 + k2))
}

/// A swap (SPRU374G p. 6-19): the whole instruction's text.
fn swap(toks: &[Tok]) -> Option<(u32, usize)> {
    let words: Vec<String> = toks
        .iter()
        .take_while(|t| !matches!(t, Tok::P("||")))
        .map(|t| match t {
            Tok::Word(w) | Tok::Num(w) => w.to_ascii_uppercase(),
            Tok::P(p) => (*p).to_owned(),
        })
        .collect();
    let text = words.join(" ").replace(" ,", ",");
    SWAPS
        .iter()
        .find(|(_, s)| *s == text)
        .map(|(c, _)| (u32::from(*c), words.len()))
}

// ---- the rewrites of TI's own spellings -----------------------------------------------------------------------------

/// Revision 2's status bit names (SPRU371F Figure 2-16): register, bit.
fn status_bit(name: &str) -> Option<(u8, u8)> {
    super::rev2::bit(name)
}

fn rewrite(toks: Vec<Tok>) -> Vec<Tok> {
    // BSET/BCLR name[, STx_55]
    if (is_word(toks.first(), "BSET") || is_word(toks.first(), "BCLR"))
        && let Some(Tok::Word(name)) = toks.get(1)
        && let Some((reg, bit)) = status_bit(name)
    {
        let st = format!("ST{reg}_55");
        let named = is_p(toks.get(2), ",") && is_word(toks.get(3), &st) && toks.len() == 4;
        if toks.len() == 2 || named {
            return vec![
                toks[0].clone(),
                Tok::P("#"),
                Tok::Num(bit.to_string()),
                Tok::P(","),
                Tok::Word(st),
            ];
        }
    }
    // XCC/XCCPART label, cond: the label is the assembler's
    if (is_word(toks.first(), "XCC") || is_word(toks.first(), "XCCPART"))
        && matches!(toks.get(1), Some(Tok::Word(w)) if reg_index(&REGS, Some(&Tok::Word(w.clone()))).is_none()
            && !["TC1", "TC2", "CARRY", "overflow"].iter().any(|k| k.eq_ignore_ascii_case(w)))
        && is_p(toks.get(2), ",")
    {
        let mut t = vec![toks[0].clone()];
        t.extend_from_slice(&toks[3..]);
        return t;
    }
    toks
}

// ---- assembling ----------------------------------------------------------------------------------------------------

/// One assembled instruction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Insn {
    /// Its row in [`ROWS`].
    pub row: usize,
    /// Its bytes.
    pub bytes: Vec<u8>,
    /// Its text as given.
    pub text: String,
}

/// The bytes of one match of row `row`, placed at `at`, with the parallel-enable bit `par`.
fn encode_match(row: usize, st: &State, at: u32, par: bool) -> Result<Vec<u8>, String> {
    let r = &ROWS[row];
    // `port()` on the template's last operand is a write, anywhere else a read
    let mem_last = r.syntax.rfind('{').is_some_and(|i| r.syntax[i..].starts_with("{M"));
    let mut fields: Vec<(u8, u32)> = Vec::new();
    let mut quals: Vec<Qual> = Vec::new();
    let mut ext = None;
    if let Some(mo) = st.mem {
        ext = mo.ext;
        if mo.mmap {
            quals.push(Qual::Mmap);
        }
        if mo.port {
            quals.push(if mem_last { Qual::PortWrite } else { Qual::PortRead });
        }
    }
    // the instruction's size decides a relative label's offset
    let size = u32::from(r.len) + st.mem.map_or(0, |mo| u32::from(mem_ext(mo.byte))) + quals.len() as u32;
    for (&l, &v) in &st.fields {
        let (_, w) = positions(r, l);
        if w == 0 {
            return Err(format!("row {row} has no field {}", l as char));
        }
        let kind = kind_of(l);
        let v = match kind {
            Some(Kind::Signed | Kind::ShiftW) => {
                let s = v as i32;
                let lo = -(1i64 << (w - 1));
                let hi = if w == 16 { 0xFFFF } else { (1i64 << (w - 1)) - 1 };
                if !(lo..=hi).contains(&i64::from(s)) {
                    return Err(format!("{} = {s} does not fit {w} signed bits", l as char));
                }
                (s as u32) & ((1u32 << w) - 1)
            }
            _ => {
                if w < 32 && v >> w != 0 {
                    return Err(format!("{} = {v:#X} does not fit {w} bits", l as char));
                }
                v
            }
        };
        fields.push((l, v));
    }
    for (&l, &target) in &st.labels {
        let (_, w) = positions(r, l);
        let v = match kind_of(l) {
            Some(Kind::RelSigned) => {
                let off = i64::from(target) - i64::from(at + size);
                if !(-(1i64 << (w - 1))..(1i64 << (w - 1))).contains(&off) {
                    return Err(format!("label {target:06X}h out of reach of L{w}"));
                }
                (off as u32) & ((1u32 << w) - 1)
            }
            Some(Kind::RelUnsigned) => {
                let off = i64::from(target) - i64::from(at + size);
                if !(0..(1i64 << w)).contains(&off) {
                    return Err(format!("label {target:06X}h out of reach of l{w}"));
                }
                off as u32
            }
            _ => {
                if w < 32 && target >> w != 0 {
                    return Err(format!("address {target:06X}h does not fit P{w}"));
                }
                target
            }
        };
        fields.push((l, v));
    }
    let e = encode(row, &fields, par, ext, &quals).map_err(|e| format!("row {row}: {e:?}"))?;
    Ok(e.bytes().to_vec())
}

/// Assembles one instruction's text at `at` (a pair's second half with `par`); `extra` sets fields the text cannot
/// spell (a row without one of them is not the instruction).
pub fn one(
    text: &str,
    at: u32,
    par: bool,
    form: Option<u16>,
    extra: &[(u8, u32)],
    ctx: &Ctx<'_>,
) -> Result<Insn, String> {
    let toks = rewrite(lex(text)?);
    // a .CR/.LR suffix on the mnemonic
    let (toks, qual) = match (toks.get(1), toks.get(2)) {
        (Some(Tok::P(".")), Some(Tok::Word(q))) if q.eq_ignore_ascii_case("CR") || q.eq_ignore_ascii_case("LR") => {
            let q = if q.eq_ignore_ascii_case("CR") {
                Qual::Cr
            } else {
                Qual::Lr
            };
            let mut t = vec![toks[0].clone()];
            t.extend_from_slice(&toks[3..]);
            (t, Some(q))
        }
        _ => (toks, None),
    };
    let only = form.map(usize::from);
    let mut best: Option<(usize, Vec<u8>)> = None;
    let mut why = String::new();
    for (i, r) in ROWS.iter().enumerate() {
        // the manual's rows: Table 6-1's instructions, no Lead3 row and no form of the tools'
        if r.role != Role::Insn || !matches!(r.cite, Cite::Table61 { .. }) || only.is_some_and(|o| o != i) {
            continue;
        }
        let items = compile(r.syntax);
        let mut out = Vec::new();
        m(&items, &toks, State::default(), ctx, &mut out);
        'next: for mut st in out {
            for &(l, v) in extra {
                if positions(r, l).1 == 0 || st.fields.get(&l).is_some_and(|&x| x != v) {
                    continue 'next;
                }
                st.fields.insert(l, v);
            }
            match encode_match(i, &st, at, par) {
                Ok(mut bytes) => {
                    if let Some(q) = qual {
                        bytes.push(q.byte());
                    }
                    if best.as_ref().is_none_or(|(_, b)| bytes.len() < b.len()) {
                        best = Some((i, bytes));
                    }
                }
                Err(e) => why = e,
            }
        }
    }
    match best {
        Some((row, bytes)) => Ok(Insn {
            row,
            bytes,
            text: text.to_owned(),
        }),
        None if why.is_empty() => Err(format!("no row's syntax takes {text:?}")),
        None => Err(format!("{text:?}: {why}")),
    }
}

/// Assembles a vector's text ([`crate::worked::Vector::ti`]'s layout) at `at`. `form` and `extra` constrain the first
/// instruction.
pub fn assemble(
    text: &str,
    at: u32,
    form: Option<u16>,
    extra: &[(u8, u32)],
    ctx: &Ctx<'_>,
) -> Result<Vec<Insn>, String> {
    let mut lines: Vec<String> = Vec::new();
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match lines.last_mut() {
            Some(prev) if l.starts_with("::") => {
                prev.push(' ');
                prev.push_str(l);
            }
            _ => lines.push(l.to_owned()),
        }
    }
    let mut out = Vec::new();
    let mut pc = at;
    for (k, line) in lines.iter().enumerate() {
        for (h, half) in line.split("||").map(str::trim).enumerate() {
            let (f, e) = if k == 0 && h == 0 {
                (form, extra)
            } else {
                (None, &[][..])
            };
            let insn = one(half, pc, h == 1, f, e, ctx)?;
            pc += insn.bytes.len() as u32;
            out.push(insn);
        }
    }
    Ok(out)
}
