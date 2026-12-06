// SPDX-License-Identifier: MPL-2.0

//! A metric's rule: a condition on the measurement `v` and the metric's parameters, every one an integer, in a small
//! language parsed and type-checked when the metric loads.
//!
//! ```text
//! condition  = conjunct { "or" conjunct }
//! conjunct   = negation { "and" negation }
//! negation   = "not" negation | comparison | "(" condition ")"
//! comparison = sum cmp sum { cmp sum }                         a chain: `a <= b < c` is `a <= b and b < c`
//!            | sum [ "not" ] "in" "(" sum { "," sum } [ "," ] ")"
//! cmp        = "==" | "!=" | "<" | "<=" | ">" | ">="
//! sum        = term { ( "+" | "-" ) term }
//! term       = "-" term | integer | name | "(" sum ")"
//! ```
//!
//! An integer is written in decimal (no leading zeros), or after `0x`, `0o` or `0b`, with single `_` between digits;
//! a name is `v` or a declared parameter. A rule is a condition, and `and`, `or` and `not` take conditions only, so a
//! rule that yields a number (`v - v`, `v != 0 and v`) is refused at load: write the comparison. Arithmetic is on
//! 128-bit integers and an overflow is an evaluation error, a defect of the metric; the language has no state, so a
//! rule is a pure function of `v` and the parameters — what makes the falsifier/witness proof prove anything. A
//! falsifier's or witness's value may be an integer expression (a `sum`) over the parameters.

use std::collections::BTreeSet;
use std::fmt::Write as _;

/// A comparison operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Cmp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Cmp {
    fn of(op: &str) -> Option<Cmp> {
        Some(match op {
            "==" => Cmp::Eq,
            "!=" => Cmp::Ne,
            "<" => Cmp::Lt,
            "<=" => Cmp::Le,
            ">" => Cmp::Gt,
            ">=" => Cmp::Ge,
            _ => return None,
        })
    }

    fn holds(self, a: i128, b: i128) -> bool {
        match self {
            Cmp::Eq => a == b,
            Cmp::Ne => a != b,
            Cmp::Lt => a < b,
            Cmp::Le => a <= b,
            Cmp::Gt => a > b,
            Cmp::Ge => a >= b,
        }
    }
}

/// An integer expression.
#[derive(Clone, Debug)]
pub(crate) enum Term {
    Int(i128),
    Name(String),
    Neg(Box<Term>),
    Add(Box<Term>, Box<Term>),
    Sub(Box<Term>, Box<Term>),
}

/// A condition: what a rule is.
#[derive(Clone, Debug)]
pub(crate) enum Cond {
    /// `a op b op c …`, each operand evaluated once, left to right, stopping at the first comparison that fails.
    Chain(Term, Vec<(Cmp, Term)>),
    /// `item in (…)`, or `not in` when `negated`.
    In {
        item: Term,
        set: Vec<Term>,
        negated: bool,
    },
    Not(Box<Cond>),
    And(Box<Cond>, Box<Cond>),
    Or(Box<Cond>, Box<Cond>),
}

/// The values of the names: `v` and the parameters.
pub(crate) type Env<'a> = [(&'a str, i128)];

impl Term {
    fn mentions(&self, name: &str) -> bool {
        match self {
            Term::Int(_) => false,
            Term::Name(n) => n == name,
            Term::Neg(a) => a.mentions(name),
            Term::Add(a, b) | Term::Sub(a, b) => a.mentions(name) || b.mentions(name),
        }
    }

    /// The value, or why there is none (an overflow).
    pub(crate) fn eval(&self, env: &Env<'_>) -> Result<i128, String> {
        let overflow = |what: &str| format!("integer overflow in {what}");
        match self {
            Term::Int(i) => Ok(*i),
            Term::Name(n) => env
                .iter()
                .find(|(k, _)| k == n)
                .map(|(_, v)| *v)
                .ok_or_else(|| format!("the name `{n}` has no value")),
            Term::Neg(a) => a.eval(env)?.checked_neg().ok_or_else(|| overflow("a negation")),
            Term::Add(a, b) => a
                .eval(env)?
                .checked_add(b.eval(env)?)
                .ok_or_else(|| overflow("an addition")),
            Term::Sub(a, b) => a
                .eval(env)?
                .checked_sub(b.eval(env)?)
                .ok_or_else(|| overflow("a subtraction")),
        }
    }
}

impl Cond {
    /// Whether the condition reads `name`.
    pub(crate) fn mentions(&self, name: &str) -> bool {
        match self {
            Cond::Chain(a, rest) => a.mentions(name) || rest.iter().any(|(_, t)| t.mentions(name)),
            Cond::In { item, set, .. } => item.mentions(name) || set.iter().any(|t| t.mentions(name)),
            Cond::Not(a) => a.mentions(name),
            Cond::And(a, b) | Cond::Or(a, b) => a.mentions(name) || b.mentions(name),
        }
    }

    /// The condition's truth, or why there is none (an overflow).
    pub(crate) fn eval(&self, env: &Env<'_>) -> Result<bool, String> {
        match self {
            Cond::Chain(first, rest) => {
                let mut left = first.eval(env)?;
                for (op, t) in rest {
                    let right = t.eval(env)?;
                    if !op.holds(left, right) {
                        return Ok(false);
                    }
                    left = right;
                }
                Ok(true)
            }
            Cond::In { item, set, negated } => {
                let x = item.eval(env)?;
                let mut found = false;
                for t in set {
                    if t.eval(env)? == x {
                        found = true;
                        break;
                    }
                }
                Ok(found != *negated)
            }
            Cond::Not(a) => Ok(!a.eval(env)?),
            Cond::And(a, b) => Ok(a.eval(env)? && b.eval(env)?),
            Cond::Or(a, b) => Ok(a.eval(env)? || b.eval(env)?),
        }
    }
}

/// A rule: `src` as a condition over `names`.
pub(crate) fn condition(src: &str, names: &BTreeSet<String>) -> Result<Cond, String> {
    match compile(src, names)? {
        Expr::Cond(c) => Ok(c),
        Expr::Term(_) => Err(format!(
            "{} is a number, not a condition: write the comparison (`v != 0`, not `v`)",
            quote(src)
        )),
    }
}

/// A case's value: `src` as an integer expression over `names`.
pub(crate) fn integer(src: &str, names: &BTreeSet<String>) -> Result<Term, String> {
    match compile(src, names)? {
        Expr::Term(t) => Ok(t),
        Expr::Cond(_) => Err(format!("{} is a condition, not a number", quote(src))),
    }
}

/// How a text becomes an integer — a `--value`, or a literal of a rule: surrounding whitespace, an optional sign,
/// then a decimal without leading zeros or digits after `0x`, `0o` or `0b`, with single `_` between digits (one may
/// follow the prefix: `0x_1F`). The error says what an integer is; the caller names the text.
pub(crate) fn parse_int(text: &str) -> Result<i128, String> {
    let bad = || "a decimal without leading zeros, or digits after 0x, 0o or 0b, is expected".to_owned();
    let t = text.trim();
    let (neg, t) = match t.as_bytes().first() {
        Some(b'-') => (true, &t[1..]),
        Some(b'+') => (false, &t[1..]),
        _ => (false, t),
    };
    let (radix, body) = match t.get(..2).map(str::to_ascii_lowercase).as_deref() {
        Some("0x") => (16, &t[2..]),
        Some("0o") => (8, &t[2..]),
        Some("0b") => (2, &t[2..]),
        _ => (10, t),
    };
    let body = if radix == 10 {
        body
    } else {
        body.strip_prefix('_').unwrap_or(body)
    };
    if body.is_empty() || body.starts_with('_') || body.ends_with('_') || body.contains("__") {
        return Err(bad());
    }
    let digits: String = body.chars().filter(|c| *c != '_').collect();
    if radix == 10 && digits.len() > 1 && digits.starts_with('0') && digits.chars().any(|c| c != '0') {
        return Err(bad());
    }
    let mut v: i128 = 0;
    for c in digits.chars() {
        let d = c.to_digit(radix).ok_or_else(bad)?;
        v = v
            .checked_mul(i128::from(radix))
            .and_then(|x| x.checked_add(i128::from(d)))
            .ok_or_else(|| "beyond 128-bit integers".to_owned())?;
    }
    Ok(if neg { -v } else { v })
}

/// A text quoted for a message: in single quotes, a backslash, a quote and the control characters escaped.
pub(crate) fn quote(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('\'');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\x{:02x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The parser
// ---------------------------------------------------------------------------------------------------------------

/// What a part of an expression is: a number or a condition (a parenthesis may hold either).
enum Expr {
    Term(Term),
    Cond(Cond),
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Int(i128),
    Name(String),
    /// A keyword (`and`, `or`, `not`, `in`) or an operator.
    Sym(&'static str),
}

const KEYWORDS: [&str; 4] = ["and", "or", "not", "in"];
/// Longest first, so `<=` is not read as `<`.
const SYMBOLS: [&str; 11] = ["==", "!=", "<=", ">=", "<", ">", "+", "-", "(", ")", ","];

/// The tokens of `src`, each with its column (from 1).
fn lex(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let mut out = Vec::new();
    let mut rest = src;
    while let Some(c) = rest.chars().next() {
        let col = src.len() - rest.len() + 1;
        if c.is_whitespace() {
            rest = &rest[c.len_utf8()..];
            continue;
        }
        if c.is_ascii_alphanumeric() || c == '_' {
            let n = rest
                .find(|x: char| !(x.is_ascii_alphanumeric() || x == '_'))
                .unwrap_or(rest.len());
            let word = &rest[..n];
            let tok = if c.is_ascii_digit() {
                Tok::Int(
                    parse_int(word)
                        .map_err(|e| format!("column {col}: cannot read {} as an integer: {e}", quote(word)))?,
                )
            } else if let Some(k) = KEYWORDS.iter().find(|k| **k == word) {
                Tok::Sym(k)
            } else {
                Tok::Name(word.to_owned())
            };
            out.push((tok, col));
            rest = &rest[n..];
            continue;
        }
        let Some(sym) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) else {
            return Err(format!("column {col}: unexpected {}", quote(&c.to_string())));
        };
        out.push((Tok::Sym(sym), col));
        rest = &rest[sym.len()..];
    }
    Ok(out)
}

struct Parser<'a> {
    toks: &'a [(Tok, usize)],
    pos: usize,
    names: &'a BTreeSet<String>,
    /// The end's column, for "expected … at the end".
    end: usize,
}

fn compile(src: &str, names: &BTreeSet<String>) -> Result<Expr, String> {
    let toks = lex(src).map_err(|e| format!("{}: {e}", quote(src)))?;
    if toks.is_empty() {
        return Err("an empty expression".to_owned());
    }
    let mut p = Parser {
        toks: &toks,
        pos: 0,
        names,
        end: src.len() + 1,
    };
    let e = p.condition().map_err(|e| format!("{}: {e}", quote(src)))?;
    if let Some((t, col)) = p.toks.get(p.pos) {
        return Err(format!("{}: column {col}: unexpected {}", quote(src), show(t)));
    }
    Ok(e)
}

fn show(t: &Tok) -> String {
    match t {
        Tok::Int(i) => i.to_string(),
        Tok::Name(n) => format!("`{n}`"),
        Tok::Sym(s) => format!("`{s}`"),
    }
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos).map(|(t, _)| t)
    }

    fn col(&self) -> usize {
        self.toks.get(self.pos).map_or(self.end, |(_, c)| *c)
    }

    fn eat(&mut self, sym: &str) -> bool {
        let hit = matches!(self.peek(), Some(Tok::Sym(s)) if *s == sym);
        if hit {
            self.pos += 1;
        }
        hit
    }

    fn expect(&mut self, sym: &str) -> Result<(), String> {
        if self.eat(sym) {
            return Ok(());
        }
        Err(match self.peek() {
            Some(t) => format!("column {}: expected `{sym}`, found {}", self.col(), show(t)),
            None => format!("expected `{sym}` at the end"),
        })
    }

    fn cond(e: Expr, what: &str) -> Result<Cond, String> {
        match e {
            Expr::Cond(c) => Ok(c),
            Expr::Term(_) => Err(format!("`{what}` takes conditions, and its operand is a number")),
        }
    }

    fn term(e: Expr, what: &str) -> Result<Term, String> {
        match e {
            Expr::Term(t) => Ok(t),
            Expr::Cond(_) => Err(format!("`{what}` takes numbers, and its operand is a condition")),
        }
    }

    fn condition(&mut self) -> Result<Expr, String> {
        let mut a = self.conjunct()?;
        while self.eat("or") {
            let b = self.conjunct()?;
            a = Expr::Cond(Cond::Or(Box::new(Self::cond(a, "or")?), Box::new(Self::cond(b, "or")?)));
        }
        Ok(a)
    }

    fn conjunct(&mut self) -> Result<Expr, String> {
        let mut a = self.negation()?;
        while self.eat("and") {
            let b = self.negation()?;
            a = Expr::Cond(Cond::And(
                Box::new(Self::cond(a, "and")?),
                Box::new(Self::cond(b, "and")?),
            ));
        }
        Ok(a)
    }

    fn negation(&mut self) -> Result<Expr, String> {
        if self.eat("not") {
            let a = self.negation()?;
            return Ok(Expr::Cond(Cond::Not(Box::new(Self::cond(a, "not")?))));
        }
        self.comparison()
    }

    fn comparison(&mut self) -> Result<Expr, String> {
        let first = self.sum()?;
        let negated_in = matches!(self.peek(), Some(Tok::Sym("not")))
            && matches!(self.toks.get(self.pos + 1), Some((Tok::Sym("in"), _)));
        if negated_in || matches!(self.peek(), Some(Tok::Sym("in"))) {
            let item = Self::term(first, "in")?;
            self.pos += if negated_in { 2 } else { 1 };
            self.expect("(")?;
            let mut set = Vec::new();
            loop {
                let e = self.sum()?;
                set.push(Self::term(e, "in")?);
                if !self.eat(",") || matches!(self.peek(), Some(Tok::Sym(")"))) {
                    break;
                }
            }
            self.expect(")")?;
            return Ok(Expr::Cond(Cond::In {
                item,
                set,
                negated: negated_in,
            }));
        }
        let mut rest = Vec::new();
        while let Some(op) = match self.peek() {
            Some(Tok::Sym(s)) => Cmp::of(s),
            _ => None,
        } {
            self.pos += 1;
            let e = self.sum()?;
            rest.push((op, Self::term(e, "a comparison")?));
        }
        if rest.is_empty() {
            return Ok(first);
        }
        Ok(Expr::Cond(Cond::Chain(Self::term(first, "a comparison")?, rest)))
    }

    fn sum(&mut self) -> Result<Expr, String> {
        let mut a = self.unary()?;
        loop {
            let add = if self.eat("+") {
                true
            } else if self.eat("-") {
                false
            } else {
                return Ok(a);
            };
            let what = if add { "+" } else { "-" };
            let b = self.unary()?;
            let (x, y) = (Box::new(Self::term(a, what)?), Box::new(Self::term(b, what)?));
            a = Expr::Term(if add { Term::Add(x, y) } else { Term::Sub(x, y) });
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("-") {
            let a = self.unary()?;
            return Ok(Expr::Term(Term::Neg(Box::new(Self::term(a, "-")?))));
        }
        let col = self.col();
        match self.toks.get(self.pos).map(|(t, _)| t.clone()) {
            Some(Tok::Int(i)) => {
                self.pos += 1;
                Ok(Expr::Term(Term::Int(i)))
            }
            Some(Tok::Name(n)) => {
                if !self.names.contains(&n) {
                    let known: Vec<&str> = self.names.iter().map(String::as_str).collect();
                    return Err(format!(
                        "column {col}: unknown name `{n}` (the names: {})",
                        known.join(", ")
                    ));
                }
                self.pos += 1;
                Ok(Expr::Term(Term::Name(n)))
            }
            Some(Tok::Sym("(")) => {
                self.pos += 1;
                let e = self.condition()?;
                self.expect(")")?;
                Ok(e)
            }
            Some(t) => Err(format!("column {col}: unexpected {}", show(&t))),
            None => Err("unexpected end".to_owned()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(ns: &[&str]) -> BTreeSet<String> {
        ns.iter().map(|n| (*n).to_owned()).collect()
    }

    fn holds(src: &str, env: &[(&str, i128)]) -> bool {
        let ns = names(&env.iter().map(|(k, _)| *k).collect::<Vec<_>>());
        condition(src, &ns)
            .unwrap_or_else(|e| panic!("{e}"))
            .eval(env)
            .unwrap_or_else(|e| panic!("{src}: {e}"))
    }

    #[test]
    fn rules_as_definitions_write_them() {
        let k = |v: i128| {
            holds(
                "v not in (0, 1, 0x20) and k_lo <= v <= k_hi",
                &[("v", v), ("k_lo", 2), ("k_hi", 65535)],
            )
        };
        assert!(!k(1) && !k(0x20) && !k(0) && !k(65536) && k(0x2A1) && k(0x19D) && k(2) && k(65535));
        assert!(holds("v == expected", &[("v", 22), ("expected", 22)]));
        assert!(!holds("v == expected", &[("v", 23), ("expected", 22)]));
        assert!(holds("v == v or v != v", &[("v", 7)]));
        assert!(!holds(
            "k_lo <= v and v <= k_hi",
            &[("v", 0x2A1), ("k_lo", 65535), ("k_hi", 2)]
        ));
        assert!(!holds("v != 0", &[("v", 0)]));
        // a falsifier's value, over the parameters only
        let t = integer("k_hi + 1", &names(&["k_hi"])).unwrap();
        assert_eq!(t.eval(&[("k_hi", 65535)]), Ok(65536));
    }

    #[test]
    fn precedence_chains_and_sets() {
        // `not` binds tighter than `and`, `and` tighter than `or`
        assert!(holds("not v == 1 and v == 2 or v == 9", &[("v", 2)]));
        assert!(holds("not v == 1 and v == 2 or v == 9", &[("v", 9)]));
        assert!(!holds("not (v == 2 or v == 9)", &[("v", 9)]));
        // a chain stops at the first comparison that fails
        assert!(holds("1 < v < 3", &[("v", 2)]) && !holds("1 < v < 3", &[("v", 3)]));
        assert!(holds("v - 1 == -1 + 3", &[("v", 3)]));
        assert!(holds("-(v - 5) == 2", &[("v", 3)]));
        assert!(holds("v in (1, 2,)", &[("v", 2)]) && holds("v not in (1,)", &[("v", 2)]));
        assert!(holds("not v in (1, 2)", &[("v", 3)]));
        assert!(holds("v == 0b101 and v == 0o5 and v == 0x_5 and v == 5", &[("v", 5)]));
    }

    #[test]
    fn what_is_refused() {
        let v = names(&["v", "k"]);
        for (src, want) in [
            ("v - v", "is a number, not a condition"),
            ("v != 0 and v", "`and` takes conditions"),
            ("not v", "`not` takes conditions"),
            ("(v == 1) + 1", "`+` takes numbers"),
            ("v in ((v == 1),)", "`in` takes numbers"),
            ("w == 1", "unknown name `w`"),
            ("v ==", "unexpected end"),
            ("v == 1 1", "column 8: unexpected 1"),
            ("v == 1.5", "unexpected '.'"),
            ("v == 007", "cannot read '007' as an integer"),
            ("v in 1", "expected `(`"),
            ("v in (1, 2", "expected `)` at the end"),
            ("", "an empty expression"),
        ] {
            let got = condition(src, &v).map(|_| ()).unwrap_err();
            assert!(got.contains(want), "{src}: {got}");
        }
        assert!(
            integer("k == 1", &v)
                .unwrap_err()
                .contains("is a condition, not a number")
        );
        let big = condition("v + v > 0", &v).unwrap();
        assert!(big.eval(&[("v", i128::MAX)]).unwrap_err().contains("overflow"));
        assert!(condition("1 < 2", &v).is_ok_and(|c| !c.mentions("v")));
    }

    #[test]
    fn integers_as_given() {
        for (text, want) in [
            ("0x19D", 413),
            (" 413 ", 413),
            ("-5", -5),
            ("+5", 5),
            ("1_000", 1000),
            ("0o17", 15),
            ("0b101", 5),
            ("0X_1f", 31),
            ("0", 0),
            ("00", 0),
        ] {
            assert_eq!(parse_int(text), Ok(want), "{text}");
        }
        for text in ["065536", "1.5", "x", "", "1__0", "_1", "1_", "0x", "0b2"] {
            assert!(parse_int(text).is_err(), "{text}");
        }
        assert!(parse_int(&"9".repeat(40)).unwrap_err().contains("beyond 128-bit"));
        assert_eq!(quote("it's\n"), "'it\\'s\\n'");
    }
}
