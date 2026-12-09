// SPDX-License-Identifier: MPL-2.0

//! nextest's filtersets as the gate names test programs by them (`.config/nextest.toml`'s overrides, the firmware
//! trials' filter): read ([`parse`]) and held to the workspace's programs ([`vacant`]), so that a renamed program is
//! found before a run rather than leaving a filter that selects less (`check-scopes`, a scope of the kind `Filter`).
//!
//! nextest refuses a `package()`, `binary()` or `binary_id()` that matches nothing, in `-E` and in its settings alike
//! ("operator didn't match any binary names", cargo-nextest 0.9.146). It passes, silently, an alternative of a regular
//! expression that matches nothing while another one matches (`binary(/corpus|parity/)` with no `parity` left), and a
//! conjunction whose parts each match a program but never the same one (`package(a) & binary(b)` once `b` moved to
//! another package). So a filter here holds when:
//! - every name its `package()`, `binary()`, `binary_id()`, `kind()`, `deps()` and `rdeps()` give matches a program
//!   (a package for the last two): a regular expression's alternatives each on its own, a group's alternatives each
//!   in its place ([`alternatives`]);
//! - every part of it joined by `|` selects a program, the predicates over tests and the platform (`test()`,
//!   `platform()`, `group()`, `default()`) taken as matching some, since a test's name is not a program's.
//!
//! A program is what nextest runs tests from: a library's (its id the package's name, its binary's name the library's),
//! a binary's (`<package>::bin/<name>`), a test target's (`<package>::<name>`), a bench's and an example's
//! (`::bench/`, `::example/`). The names' matchers are nextest's: `=` equal, `~` contains, `/…/` a regular
//! expression found anywhere in the name, `#` a glob; without a prefix a glob, but `test()`'s contains and `kind()`'s,
//! `platform()`'s and `group()`'s equal.

use std::fmt;

use regex::Regex;

/// A test program, as nextest names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Program {
    /// Its package.
    pub(crate) package: String,
    /// Its binary's name: the target's (a library's is its crate's name, `_` for `-`).
    pub(crate) name: String,
    /// Its id: `<package>` (the library), `<package>::<name>` (a test target), `<package>::bin/<name>`, …
    pub(crate) id: String,
    /// Its kind: `lib`, `proc-macro`, `bin`, `test`, `bench` or `example`.
    pub(crate) kind: String,
}

impl Program {
    /// The program of `package`'s target `target` of cargo's kinds `kinds`; `None` for a target nextest runs no test
    /// from (a build script).
    pub(crate) fn of(package: &str, target: &str, kinds: &[String]) -> Option<Program> {
        let kind = kinds.iter().find_map(|k| match k.as_str() {
            "lib" | "rlib" | "dylib" | "cdylib" | "staticlib" => Some("lib"),
            "proc-macro" => Some("proc-macro"),
            "bin" => Some("bin"),
            "test" => Some("test"),
            "bench" => Some("bench"),
            "example" => Some("example"),
            _ => None,
        })?;
        let id = match kind {
            "lib" | "proc-macro" => package.to_owned(),
            "test" => format!("{package}::{target}"),
            other => format!("{package}::{other}/{target}"),
        };
        Some(Program {
            package: package.to_owned(),
            name: target.to_owned(),
            id,
            kind: kind.to_owned(),
        })
    }
}

/// How a matcher compares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// `=`: the whole name.
    Equal,
    /// `~`: within the name.
    Contains,
    /// `#`: a glob over the whole name.
    Glob,
    /// `/…/`: a regular expression found anywhere in the name.
    Regex,
}

/// A predicate's name to match, a glob and a regular expression compiled once.
#[derive(Clone, Debug)]
struct Matcher {
    how: How,
    text: String,
    re: Option<Regex>,
}

impl PartialEq for Matcher {
    fn eq(&self, other: &Matcher) -> bool {
        self.how == other.how && self.text == other.text
    }
}

impl Eq for Matcher {}

impl Matcher {
    /// `text` matched as `how` says, or why a glob or a regular expression does not compile.
    fn new(how: How, text: String) -> Result<Matcher, String> {
        let re = match how {
            How::Equal | How::Contains => None,
            How::Glob => Some(Regex::new(&glob_regex(&text)).map_err(|e| format!("`{text}` is no glob: {e}"))?),
            How::Regex => Some(Regex::new(&text).map_err(|e| format!("`/{text}/` is no regular expression: {e}"))?),
        };
        Ok(Matcher { how, text, re })
    }

    /// Whether `value` matches.
    fn matches(&self, value: &str) -> bool {
        match (&self.how, &self.re) {
            (How::Equal, _) => value == self.text,
            (How::Contains, _) => value.contains(self.text.as_str()),
            (How::Glob | How::Regex, re) => re.as_ref().is_some_and(|re| re.is_match(value)),
        }
    }

    /// Each alternative on its own: a regular expression's ([`alternatives`]; itself whole should one not compile
    /// alone), else itself.
    fn alternatives(&self) -> Vec<Matcher> {
        let split = match self.how {
            How::Regex => alternatives(&self.text)
                .into_iter()
                .map(|text| Matcher::new(How::Regex, text))
                .collect::<Result<Vec<_>, _>>()
                .ok(),
            _ => None,
        };
        split.unwrap_or_else(|| vec![self.clone()])
    }

    /// As written in a predicate whose own matcher is `default`: its prefix only where it is another.
    fn shown(&self, default: How) -> String {
        match self.how {
            How::Regex => format!("/{}/", self.text),
            how if how == default => self.text.clone(),
            How::Equal => format!("={}", self.text),
            How::Contains => format!("~{}", self.text),
            How::Glob => format!("#{}", self.text),
        }
    }
}

/// A glob as an anchored regular expression: `*` any run of characters, `?` one, `[…]` a class (`[!…]` its
/// complement), anything else itself.
fn glob_regex(glob: &str) -> String {
    let mut out = String::from("^");
    let mut chars = glob.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => out.push_str(".*"),
            '?' => out.push('.'),
            '[' => {
                out.push('[');
                if chars.peek() == Some(&'!') {
                    chars.next();
                    out.push('^');
                }
                for d in chars.by_ref() {
                    if d == ']' {
                        break;
                    }
                    if d == '\\' || d == '[' {
                        out.push('\\');
                    }
                    out.push(d);
                }
                out.push(']');
            }
            other => out.push_str(&regex::escape(&other.to_string())),
        }
    }
    out.push('$');
    out
}

/// What a predicate over the programs matches against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    /// `package()`: the program's package.
    Package,
    /// `binary()`: its binary's name.
    Binary,
    /// `binary_id()`: its id.
    BinaryId,
    /// `kind()`: its kind.
    Kind,
    /// `deps()` and `rdeps()`: a package of the graph, of the program's dependencies or dependents.
    Graph,
}

impl Field {
    /// The matcher its predicate takes without a prefix.
    fn default_how(self) -> How {
        match self {
            Field::Kind => How::Equal,
            Field::Package | Field::Binary | Field::BinaryId | Field::Graph => How::Glob,
        }
    }

    /// What its names are, in words.
    fn what(self) -> &'static str {
        match self {
            Field::Package | Field::Graph => "package",
            Field::Binary => "binary's name",
            Field::BinaryId => "binary id",
            Field::Kind => "kind",
        }
    }
}

/// A filterset.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Expr {
    /// `all()`, `none()`.
    Const(bool),
    /// A predicate over the programs (`deps()` and `rdeps()`: its name a package's, whatever it selects).
    Program(&'static str, Field, Matcher),
    /// A predicate over the tests or the platform (`test()`, `platform()`, `group()`, `default()`): it may match some
    /// tests of any program.
    Other(String, Option<Matcher>),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Minus(Box<Expr>, Box<Expr>),
}

impl fmt::Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Expr::Const(true) => write!(f, "all()"),
            Expr::Const(false) => write!(f, "none()"),
            Expr::Program(name, field, m) => write!(f, "{name}({})", m.shown(field.default_how())),
            Expr::Other(name, None) => write!(f, "{name}()"),
            Expr::Other(name, Some(m)) => write!(f, "{name}({})", m.shown(other_how(name))),
            Expr::Not(e) => write!(f, "not ({e})"),
            Expr::And(a, b) => write!(f, "({a} & {b})"),
            Expr::Or(a, b) => write!(f, "({a} | {b})"),
            Expr::Minus(a, b) => write!(f, "({a} - {b})"),
        }
    }
}

/// The matcher a predicate over the tests or the platform takes without a prefix.
fn other_how(name: &str) -> How {
    if name == "test" { How::Contains } else { How::Equal }
}

/// Whether a filter selects a program: no, some of its tests maybe, or all of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tri {
    No,
    Maybe,
    Yes,
}

impl Tri {
    fn not(self) -> Tri {
        match self {
            Tri::No => Tri::Yes,
            Tri::Maybe => Tri::Maybe,
            Tri::Yes => Tri::No,
        }
    }
}

impl Expr {
    /// Whether it selects `p`.
    fn eval(&self, p: &Program) -> Tri {
        let yes = |b: bool| if b { Tri::Yes } else { Tri::No };
        match self {
            Expr::Const(b) => yes(*b),
            Expr::Program(_, Field::Package, m) => yes(m.matches(&p.package)),
            Expr::Program(_, Field::Binary, m) => yes(m.matches(&p.name)),
            Expr::Program(_, Field::BinaryId, m) => yes(m.matches(&p.id)),
            Expr::Program(_, Field::Kind, m) => yes(m.matches(&p.kind)),
            Expr::Program(_, Field::Graph, _) | Expr::Other(..) => Tri::Maybe,
            Expr::Not(e) => e.eval(p).not(),
            Expr::And(a, b) => a.eval(p).min(b.eval(p)),
            Expr::Or(a, b) => a.eval(p).max(b.eval(p)),
            Expr::Minus(a, b) => a.eval(p).min(b.eval(p).not()),
        }
    }

    /// Its predicates over the programs, in order.
    fn atoms<'a>(&'a self, out: &mut Vec<(&'static str, Field, &'a Matcher)>) {
        match self {
            Expr::Program(name, field, m) => out.push((name, *field, m)),
            Expr::Const(_) | Expr::Other(..) => {}
            Expr::Not(e) => e.atoms(out),
            Expr::And(a, b) | Expr::Or(a, b) | Expr::Minus(a, b) => {
                a.atoms(out);
                b.atoms(out);
            }
        }
    }

    /// Its parts joined by `|` at its top, in order.
    fn parts(&self) -> Vec<&Expr> {
        match self {
            Expr::Or(a, b) => {
                let mut v = a.parts();
                v.extend(b.parts());
                v
            }
            other => vec![other],
        }
    }
}

/// The filterset parser: nextest's grammar, `not` (or `!`) binding tighter than `&` (`and`) and `-`, which bind
/// tighter than `|` (`or`, `+`), each left to right.
struct Parser<'a> {
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        self.text.get(self.at..).unwrap_or_default()
    }

    fn skip_space(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start().len();
    }

    /// Takes `token` (a word only where no name character follows it).
    fn take(&mut self, token: &str) -> bool {
        self.skip_space();
        let rest = self.rest();
        let Some(after) = rest.strip_prefix(token) else {
            return false;
        };
        let word = token.chars().all(|c| c.is_ascii_alphabetic());
        if word && after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_') {
            return false;
        }
        self.at += token.len();
        true
    }

    fn or(&mut self) -> Result<Expr, String> {
        let mut e = self.and()?;
        while self.take("|") || self.take("+") || self.take("or") {
            e = Expr::Or(Box::new(e), Box::new(self.and()?));
        }
        Ok(e)
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut e = self.unary()?;
        loop {
            if self.take("&") || self.take("and") {
                e = Expr::And(Box::new(e), Box::new(self.unary()?));
            } else if self.take("-") {
                e = Expr::Minus(Box::new(e), Box::new(self.unary()?));
            } else {
                return Ok(e);
            }
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.take("not") || self.take("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.take("(") {
            let e = self.or()?;
            if !self.take(")") {
                return Err(format!("a `)` expected at {}", self.at));
            }
            return Ok(e);
        }
        self.atom()
    }

    fn atom(&mut self) -> Result<Expr, String> {
        self.skip_space();
        let name: String = self
            .rest()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if name.is_empty() {
            return Err(format!("a predicate expected at {}", self.at));
        }
        self.at += name.len();
        if !self.take("(") {
            return Err(format!("`{name}` is not followed by `(`"));
        }
        let field = match name.as_str() {
            "package" => Some(("package", Field::Package)),
            "binary" => Some(("binary", Field::Binary)),
            "binary_id" => Some(("binary_id", Field::BinaryId)),
            "kind" => Some(("kind", Field::Kind)),
            "deps" => Some(("deps", Field::Graph)),
            "rdeps" => Some(("rdeps", Field::Graph)),
            "test" | "platform" | "group" | "all" | "none" | "default" => None,
            other => return Err(format!("`{other}` is no predicate of nextest's")),
        };
        let default = field.map_or_else(|| other_how(&name), |(_, f)| f.default_how());
        let matcher = self.matcher(default)?;
        match (name.as_str(), field, matcher) {
            ("all" | "none", _, None) => Ok(Expr::Const(name == "all")),
            ("all" | "none" | "default", _, Some(_)) => Err(format!("`{name}()` takes nothing")),
            (_, Some((n, f)), Some(m)) => Ok(Expr::Program(n, f, m)),
            (_, Some(_), None) => Err(format!("`{name}()` needs a name")),
            (_, None, m) => Ok(Expr::Other(name, m)),
        }
    }

    /// A predicate's matcher and its closing `)` (`None`: nothing between the parentheses); `default` where it has no
    /// prefix.
    fn matcher(&mut self, default: How) -> Result<Option<Matcher>, String> {
        if self.take(")") {
            return Ok(None);
        }
        let rest = self.rest();
        if let Some(body) = rest.strip_prefix('/') {
            // a regular expression: to the `/` before the closing `)`, `\/` a slash in it
            let mut chars = body.char_indices();
            while let Some((i, c)) = chars.next() {
                match c {
                    '\\' => {
                        chars.next();
                    }
                    '/' if body[i + 1..].trim_start().starts_with(')') => {
                        let text = body[..i].to_owned();
                        self.at += 1 + i + 1;
                        self.take(")");
                        return Matcher::new(How::Regex, text).map(Some);
                    }
                    _ => {}
                }
            }
            return Err(String::from("a regular expression without its closing `/)`"));
        }
        // a name: to the closing `)`, `\` taking the next character as itself
        let (how, skip) = match rest.chars().next() {
            Some('=') => (How::Equal, 1),
            Some('~') => (How::Contains, 1),
            Some('#') => (How::Glob, 1),
            _ => (default, 0),
        };
        let mut text = String::new();
        let mut chars = rest[skip..].char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '\\' => {
                    if let Some((_, n)) = chars.next() {
                        text.push(n);
                    }
                }
                ')' => {
                    self.at += skip + i + 1;
                    let text = text.trim_end().to_owned();
                    return Matcher::new(how, text).map(Some);
                }
                other => text.push(other),
            }
        }
        Err(String::from("a name without its closing `)`"))
    }
}

/// The filterset `text`, or why it does not parse.
fn parse(text: &str) -> Result<Expr, String> {
    let mut p = Parser { text, at: 0 };
    let e = p.or()?;
    p.skip_space();
    if p.at < text.len() {
        return Err(format!("`{}` left over", p.rest()));
    }
    Ok(e)
}

/// `re`'s parentheses and bars that are not escaped and not in a character class: each one's offset, the character,
/// and its depth in groups (a group's own parentheses at the depth outside it).
fn structure(re: &str) -> Vec<(usize, char, usize)> {
    let (mut out, mut depth, mut class) = (Vec::new(), 0_usize, false);
    let mut chars = re.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '[' if !class => {
                class = true;
                // a `]` first in a class (after its `^`) is itself
                if chars.peek().is_some_and(|(_, n)| *n == '^') {
                    chars.next();
                }
                if chars.peek().is_some_and(|(_, n)| *n == ']') {
                    chars.next();
                }
            }
            ']' if class => class = false,
            _ if class => {}
            '(' => {
                out.push((i, c, depth));
                depth += 1;
            }
            ')' => {
                depth = depth.saturating_sub(1);
                out.push((i, c, depth));
            }
            '|' => out.push((i, c, depth)),
            _ => {}
        }
    }
    out
}

/// `re` split at its own top-level `|`.
fn split_top(re: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, c, depth) in structure(re) {
        if c == '|' && depth == 0 {
            out.push(&re[from..i]);
            from = i + 1;
        }
    }
    out.push(&re[from..]);
    out
}

/// The first group of `re` whose content has alternatives of its own: where its content starts (after `(`, `(?:`,
/// `(?i:` or `(?P<name>`) and the offset of its `)`.
fn group_with_alternatives(re: &str) -> Option<(usize, usize)> {
    let marks = structure(re);
    for (k, &(open, c, depth)) in marks.iter().enumerate() {
        if c != '(' {
            continue;
        }
        let Some(close) = marks[k + 1..]
            .iter()
            .find(|&&(_, c2, d2)| c2 == ')' && d2 == depth)
            .map(|&(i, ..)| i)
        else {
            continue;
        };
        let start = match re[open + 1..close].strip_prefix('?') {
            // a group's flags or name before its content; flags alone, `(?i)`, hold no content
            Some(head) => match head.find([':', '>']) {
                Some(j) => open + 2 + j + 1,
                None => continue,
            },
            None => open + 1,
        };
        if split_top(&re[start..close]).len() > 1 {
            return Some((start, close));
        }
    }
    None
}

/// The alternatives of the regular expression `re`, each a regular expression of its own: its top-level ones, and
/// each group's alternatives put one at a time in its place (`::(a|b)$` is `::(a)$` and `::(b)$`); at most 64.
pub(crate) fn alternatives(re: &str) -> Vec<String> {
    fn expand(re: &str, out: &mut Vec<String>) {
        if out.len() >= 64 {
            out.push(re.to_owned());
            return;
        }
        match group_with_alternatives(re) {
            None => out.push(re.to_owned()),
            Some((start, close)) => {
                for alt in split_top(&re[start..close]) {
                    expand(&format!("{}{alt}{}", &re[..start], &re[close..]), out);
                }
            }
        }
    }
    let mut out = Vec::new();
    for alt in split_top(re) {
        expand(alt, &mut out);
    }
    out
}

/// What leaves the filterset `text` naming a program the workspace lacks, against `programs`: why it does not parse;
/// each name of a predicate over the programs (each alternative on its own) that matches no program, a package for
/// `deps()` and `rdeps()`; and, those apart, each part joined by `|` that selects no program. None: it holds.
pub(crate) fn vacant(text: &str, programs: &[Program]) -> Vec<String> {
    let e = match parse(text) {
        Ok(e) => e,
        Err(why) => return vec![format!("it does not parse: {why}")],
    };
    let mut out = Vec::new();
    let mut atoms = Vec::new();
    e.atoms(&mut atoms);
    let mut vacant_atoms = Vec::new();
    for (name, field, m) in atoms {
        let whole = format!("{name}({})", m.shown(field.default_how()));
        for alt in m.alternatives() {
            let hit = programs.iter().any(|p| match field {
                Field::Package | Field::Graph => alt.matches(&p.package),
                Field::Binary => alt.matches(&p.name),
                Field::BinaryId => alt.matches(&p.id),
                Field::Kind => alt.matches(&p.kind),
            });
            if !hit {
                let one = format!("{name}({})", alt.shown(field.default_how()));
                let of = if one == whole {
                    String::new()
                } else {
                    format!(" (an alternative of `{whole}`)")
                };
                out.push(format!("`{one}`{of} matches no test program's {}", field.what()));
                vacant_atoms.push(whole.clone());
            }
        }
    }
    for part in e.parts() {
        let shown = part.to_string();
        if vacant_atoms.iter().any(|a| shown.contains(a.as_str())) {
            continue;
        }
        if programs.iter().all(|p| part.eval(p) == Tri::No) {
            out.push(format!("`{shown}` selects no test program"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Expr, Field, How, Matcher, Program, alternatives, parse, vacant};

    fn program(package: &str, target: &str, kind: &str) -> Program {
        Program::of(package, target, &[kind.to_owned()]).expect("a program")
    }

    fn programs() -> Vec<Program> {
        vec![
            program("ngfxe-tests", "ngfxe_tests", "lib"),
            program("ngfxe-tests", "xlat_schedules", "test"),
            program("ngfxe-tests", "factory", "test"),
            program("ngfxe-tests", "golden_trials", "test"),
            program("ngfxe-tests", "bb5_corpus", "test"),
            program("ngfxe-emu-machine", "event_order", "test"),
            program("xtask", "xtask", "bin"),
        ]
    }

    /// A program is named as nextest names it: a library by its package, a binary by `bin/`, a test target by its name;
    /// a build script is none.
    #[test]
    fn a_program_is_named_as_nextest_names_it() {
        let ids: Vec<String> = programs().into_iter().map(|p| p.id).collect();
        assert_eq!(ids[..2], ["ngfxe-tests", "ngfxe-tests::xlat_schedules"]);
        assert_eq!(ids[6], "xtask::bin/xtask");
        assert_eq!(program("a-b", "a_b", "rlib").id, "a-b");
        assert_eq!(program("a", "ex", "example").id, "a::example/ex");
        assert!(Program::of("a", "build-script-build", &[String::from("custom-build")]).is_none());
    }

    /// The grammar: the predicates with their own matchers and the prefixes, the operators and their precedence, a
    /// regular expression with a `)` in it; what does not parse says why.
    #[test]
    fn a_filterset_is_read_as_nextest_reads_it() {
        let e = parse("package(ngfxe-tests) & binary(event_order) & (test(=a::b) | test(c))").unwrap();
        assert_eq!(
            e.to_string(),
            "((package(ngfxe-tests) & binary(event_order)) & (test(=a::b) | test(c)))"
        );
        assert_eq!(parse("a() ").unwrap_err(), "`a` is no predicate of nextest's");
        let firmware = r"test(/^\[NGFXE_[A-Z0-9_]+\]/) | binary_id(/::(.*corpus|golden_trials)$/)";
        assert_eq!(
            parse(firmware).unwrap().to_string(),
            r"(test(/^\[NGFXE_[A-Z0-9_]+\]/) | binary_id(/::(.*corpus|golden_trials)$/))"
        );
        // `-` and `&` bind tighter than `|`, `not` tighter than both
        assert_eq!(
            parse("all() | binary(x) - kind(test) & not binary(~y)")
                .unwrap()
                .to_string(),
            "(all() | ((binary(x) - kind(test)) & not (binary(~y))))"
        );
        assert_eq!(
            parse("binary(a) or binary(b) + not binary(c) and binary(d)")
                .unwrap()
                .to_string(),
            "((binary(a) | binary(b)) | (not (binary(c)) & binary(d)))"
        );
        assert_eq!(
            parse("binary_id(#x::*)").unwrap(),
            Expr::Program(
                "binary_id",
                Field::BinaryId,
                Matcher::new(How::Glob, String::from("x::*")).unwrap()
            )
        );
        for bad in [
            "binary(x) &",
            "binary(x",
            "binary(/x)",
            "(binary(x)",
            "binary()",
            "all(x)",
            "x y",
            "binary(/a(b/)",
        ] {
            assert!(parse(bad).is_err(), "{bad} parsed");
        }
    }

    /// A regular expression's alternatives, each on its own: its top-level ones, a group's put in its place one at a
    /// time; a class's `|` and an escaped one are no alternative, and flags alone are no group.
    #[test]
    fn a_regular_expression_is_split_into_its_alternatives() {
        assert_eq!(alternatives("corpus|parity|boot"), ["corpus", "parity", "boot"]);
        assert_eq!(
            alternatives("::(.*corpus|session_landmarks)$"),
            ["::(.*corpus)$", "::(session_landmarks)$"]
        );
        assert_eq!(
            alternatives("^(?:a|b)(c|d)$"),
            ["^(?:a)(c)$", "^(?:a)(d)$", "^(?:b)(c)$", "^(?:b)(d)$"]
        );
        assert_eq!(alternatives(r"a[|]b|c\|d"), [r"a[|]b", r"c\|d"]);
        assert_eq!(alternatives("x(y(z|w))"), ["x(y(z))", "x(y(w))"]);
        assert_eq!(alternatives("(?i)a|b"), ["(?i)a", "b"]);
        assert_eq!(alternatives("(?P<n>a|b)"), ["(?P<n>a)", "(?P<n>b)"]);
    }

    /// A renamed program fails the filter that names it, whatever the form: a binary id, an alternative of a regular
    /// expression, a group's alternative, a conjunction that no longer meets one program; the filter as written holds.
    #[test]
    fn a_renamed_program_fails_the_filter_that_names_it() {
        let have = programs();
        let mut renamed = programs();
        renamed[1] = program("ngfxe-tests", "xlat_runs", "test");
        renamed[3] = program("ngfxe-tests", "golden_trial", "test");
        renamed[5] = program("ngfxe-emu-core", "event_order", "test");
        for filter in [
            "binary_id(ngfxe-tests::xlat_schedules) | binary_id(ngfxe-tests::factory)",
            "binary(/corpus|xlat_schedules/)",
            r"test(/^\[NGFXE_/) | binary_id(/::(.*corpus|golden_trials)$/)",
            "package(ngfxe-emu-machine) & binary(event_order) & test(=second_agent::a)",
            "not (binary_id(/::(golden_trials|factory)$/))",
        ] {
            assert_eq!(vacant(filter, &have), Vec::<String>::new(), "{filter}");
            assert!(!vacant(filter, &renamed).is_empty(), "{filter}: the rename went unseen");
        }
        assert_eq!(
            vacant("binary_id(ngfxe-tests::xlat_schedules)", &renamed),
            ["`binary_id(ngfxe-tests::xlat_schedules)` matches no test program's binary id"]
        );
        assert_eq!(
            vacant("binary(/corpus|parity/)", &have),
            [
                "`binary(/parity/)` (an alternative of `binary(/corpus|parity/)`) matches no test program's binary's name"
            ]
        );
        assert_eq!(
            vacant("package(ngfxe-emu-machine) & binary(factory)", &have),
            ["`(package(ngfxe-emu-machine) & binary(factory))` selects no test program"]
        );
        assert_eq!(
            vacant("binary(x", &have),
            ["it does not parse: a name without its closing `)`"]
        );
        // a test's own predicate is no program's: a filter of tests alone holds
        assert!(vacant("test(=nothing::here) | test(/^x/)", &have).is_empty());
    }

    /// The gate's own filters and the test runner's settings parse.
    #[test]
    fn the_gates_filters_and_the_settings_parse() {
        for (what, f) in crate::gate::validate::nextest_filters() {
            assert!(parse(&f).is_ok(), "{what}: {f}");
        }
        let text =
            std::fs::read_to_string(crate::util::tree::repo_root().join(".config").join("nextest.toml")).unwrap();
        let filters = crate::gate::scopes::nextest_settings_filters(&text).unwrap();
        assert!(filters.len() >= 6, "{filters:?}");
        for (at, f) in filters {
            assert!(parse(&f).is_ok(), "{at}: {f}");
        }
    }
}
