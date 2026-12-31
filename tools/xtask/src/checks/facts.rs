// SPDX-License-Identifier: MPL-2.0

//! `check-facts`: no bare hardware value in a descriptor type.
//!
//! **Scope.** Every type (`struct`, `enum`) defined in `src/` of the descriptor crates: `ngfxe-desc`, `ngfxe-parts` and
//! each `ngfxe-products-*`. The fact machinery itself (`ngfxe-desc/src/fact.rs`) and every item under `#[cfg(test)]`
//! are out of scope.
//!
//! **Value types** are the types a `Fact` may hold: the primitives, and every type named in an `impl FactValue for
//! <Type>` of the scanned sources. Their own fields are plain values and are not checked. Type aliases are seen
//! through: an alias whose type reaches a value type is a value type (`type Hz = u32;`), an alias of `Fact` is `Fact`.
//!
//! **The rule.** Every other type is a descriptor type, and each of its fields — named fields, tuple fields, and the
//! fields of each enum variant — must be one of:
//! 1. a fact: `Fact<…>` or `Option<Fact<…>>`;
//! 2. evidence: `Ev`, or a slice or array of it;
//! 3. a label: a field named `id`, `title`, `name`, `names`, `designator` or `default_skin` whose type is
//!    `&'static str`, an `Option` of one or a slice of them (identities and names chosen for people, not hardware
//!    values);
//! 4. structure: a type that, after peeling references, slices, arrays, tuples and `Option`, is neither a primitive nor
//!    a value type — a descriptor, a selector enum, a reference to either;
//! 5. any field of a *fact record*: a struct or variant that has a field `ev: Ev` is one fact, and that evidence
//!    covers all of its fields.
//!
//! Anything else — a primitive or a value type reached without a `Fact` around it — is a bare hardware value, and a
//! finding. `--self-test` proves the rule catches each shape and passes each allowed one.
//!
//! **The machine digest's impls** (`ngfxe_desc::digest`): each `impl DigestRecord for <Type>` and
//! `impl MachineDigest for <Type>` destructures its type exhaustively, and so does each
//! `digest_fields!(<Type> { field => "key", … } skip { … })` table, so a field added to a descriptor fails to compile
//! until its impl writes it or names it as skipped. Two findings keep that true: a `..` in such an impl, and a named
//! field skipped (`name: _`, a name in a table's `skip`) that is neither a label nor evidence ([`DIGEST_SKIPS`], a
//! type's own [`DIGEST_SKIPS_OF`]): what documents a value stays out of the digest, every value goes in. (A tuple field
//! skipped, `Unrecorded(_)`, is a variant's evidence.)

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;

use crate::util::lex;
use crate::util::lex::code_only;
use crate::util::{report::Report, tree::Source, tree::files_where};

use crate::util::report::Check;

/// `check-facts`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-facts", check, self_test);

pub(crate) const SCOPE: &[&str] = &[
    "src/emulator/libs/phones/ngfxe-desc/src/**",
    "src/emulator/libs/phones/ngfxe-parts/src/**",
    "src/emulator/libs/phones/ngfxe-products-*/src/**",
];

/// The fact machinery and the machine digest's encoding (its writer, its keys, its leaves): out of scope.
pub(crate) const MACHINERY: &[&str] = &[
    "src/emulator/libs/phones/ngfxe-desc/src/fact.rs",
    "src/emulator/libs/phones/ngfxe-desc/src/digest.rs",
];

/// The fields a digest impl may skip, of any type: what documents a value — a title, the parts list's own words, a
/// reference designator, evidence, bulletins.
const DIGEST_SKIPS: &[&str] = &["title", "desc", "refdes", "ev", "bulletins"];

/// The fields of one type a digest impl may skip: the board's id (in the configuration id already), its HWIDs and
/// legality (they choose builds and units, never the machine), its connectors (a plug reaches the machine as a key of
/// its key set), its poses (how a person holds the phone at each position of its switch and what they see and reach;
/// the machine has the switch), how long the power key is held at a start (what a person does, a session's own setting)
/// and to switch off (a person again), what the power key switches (an app words its button by it; the machine has the
/// key's line alone), the press that switches a telephone on at a start (an app's; the machine is given the key's
/// edges), how long after its press a photo may first be written (an app that stops the phone waits by it; the machine
/// writes when its software does), what a user guide calls a key, where the key is on the phone and how its navigation
/// key moves (for people and the page that draws it; the machine knows a key by its name), what a keyboard's keys type
/// (an app presses a character's keys by it; the machine has the keys' lines alone), how its software reads a touch
/// screen (an app lays a finger's way out by it; the machine has the film's edges and the controller's lines), a node's
/// lights (outputs worked out again at a restore from saved pins and registers, never read back), how a display's glass
/// looks (an app paints by it; the machine keeps the controller's own cells), how a buzzer sounds (the mixer plays by
/// it; the machine keeps the pulses), how loud a loudspeaker amplifier plays (the mixer plays by its gain and level;
/// the machine keeps its line), and how loud a phone's sounds play against their defaults and its earpiece beside its
/// other outputs (the mixer plays by the power chip's codes against them; the machine keeps the registers).
const DIGEST_SKIPS_OF: &[&str] = &[
    "Board.id",
    "Board.hwid",
    "Board.legality",
    "Board.connectors",
    "Board.poses",
    "Keypad.start_hold_ms",
    "Keypad.off_hold_ms",
    "Keypad.power",
    "Keypad.telephone_start",
    "Keypad.photo_within_ms",
    "Keypad.second",
    "Keypad.strokes",
    "Keypad.titles",
    "Keypad.marks",
    "Keypad.places",
    "Keypad.nav",
    "Keypad.typing",
    "Omap1Point.pace",
    "Node.lights",
    "PanelPart.glass",
    "UemSetup.buzzer",
    "AmplifierPart.gain_q16",
    "AmplifierPart.level_q16",
    "UemSetup.earpiece_below_db",
    "UemSetup.volume",
    "UemSetup.radio",
];

const LABELS: &[&str] = &["id", "title", "name", "names", "designator", "default_skin"];

const PRIMITIVES: &[&str] = &[
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize", "bool", "char", "f32",
    "f64", "str",
];

/// One type definition found in a source.
struct TypeDef {
    name: String,
    line: usize,
    /// Each field list: one for a struct; one per variant for an enum (with the variant's name).
    records: Vec<(Option<String>, Vec<Field>)>,
}

struct Field {
    /// `None` for a tuple field.
    name: Option<String>,
    ty: String,
}

/// Splits at top-level commas (outside (), [], {}, <>).
fn split_top(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (i, &c) in b.iter().enumerate() {
        match c {
            b'(' | b'[' | b'{' | b'<' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b'>' if !(i > 0 && b[i - 1] == b'-') => depth -= 1,
            b',' if depth == 0 => {
                out.push(s[start..i].to_owned());
                start = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[start..].to_owned());
    out.into_iter()
        .map(|x| x.trim().to_owned())
        .filter(|x| !x.is_empty())
        .collect()
}

/// Drops leading attributes (`#[…]`) and a visibility (`pub`, `pub(crate)` …).
fn strip_prefixes(mut s: &str) -> &str {
    loop {
        s = s.trim_start();
        if s.starts_with("#[") {
            let b = s.as_bytes();
            match lex::matching(b, 1) {
                Some(end) => s = &s[end..],
                None => return s,
            }
            continue;
        }
        if let Some(rest) = s.strip_prefix("pub") {
            let rest_t = rest.trim_start();
            if rest_t.starts_with('(') {
                let b = rest_t.as_bytes();
                if let Some(end) = lex::matching(b, 0) {
                    s = &rest_t[end..];
                    continue;
                }
            }
            if rest.starts_with(|c: char| c.is_whitespace()) {
                s = rest;
                continue;
            }
        }
        return s;
    }
}

/// The index of the first single `:` (not part of `::`).
fn single_colon(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    (0..b.len()).find(|&i| b[i] == b':' && b.get(i + 1) != Some(&b':') && (i == 0 || b[i - 1] != b':'))
}

fn named_fields(body: &str) -> Vec<Field> {
    split_top(body)
        .iter()
        .filter_map(|f| {
            let f = strip_prefixes(f);
            let at = single_colon(f)?;
            Some(Field {
                name: Some(f[..at].trim().to_owned()),
                ty: normalize(&f[at + 1..]),
            })
        })
        .collect()
}

fn tuple_fields(body: &str) -> Vec<Field> {
    split_top(body)
        .iter()
        .map(|f| Field {
            name: None,
            ty: normalize(strip_prefixes(f)),
        })
        .collect()
}

fn normalize(ty: &str) -> String {
    ty.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Every `struct` and `enum` defined in `code` (comments and strings already blanked).
fn type_defs(code: &str) -> Vec<TypeDef> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let kw = if code[i..].starts_with("struct") {
            "struct"
        } else if code[i..].starts_with("enum") {
            "enum"
        } else {
            i += 1;
            continue;
        };
        let before_ok = i == 0 || !lex::is_ident(b[i - 1]);
        let after = i + kw.len();
        let after_ok = after < b.len() && b[after].is_ascii_whitespace();
        if !(before_ok && after_ok) {
            i += 1;
            continue;
        }
        let line = code[..i].bytes().filter(|&c| c == b'\n').count() + 1;
        let mut j = after;
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        let ns = j;
        while j < b.len() && lex::is_ident(b[j]) {
            j += 1;
        }
        let name = code[ns..j].to_owned();
        while j < b.len() && b[j].is_ascii_whitespace() {
            j += 1;
        }
        if b.get(j) == Some(&b'<') {
            j = lex::matching(b, j).unwrap_or(j + 1);
        }
        // skip a where clause or whitespace up to the body
        while j < b.len() && !matches!(b[j], b'{' | b'(' | b';') {
            j += 1;
        }
        let mut records = Vec::new();
        match (kw, b.get(j)) {
            ("struct", Some(b'{')) => {
                let end = lex::matching(b, j).unwrap_or(b.len());
                records.push((None, named_fields(&code[j + 1..end.saturating_sub(1)])));
                j = end;
            }
            ("struct", Some(b'(')) => {
                let end = lex::matching(b, j).unwrap_or(b.len());
                records.push((None, tuple_fields(&code[j + 1..end.saturating_sub(1)])));
                j = end;
            }
            ("enum", Some(b'{')) => {
                let end = lex::matching(b, j).unwrap_or(b.len());
                for v in split_top(&code[j + 1..end.saturating_sub(1)]) {
                    let v = strip_prefixes(&v);
                    let vb = v.as_bytes();
                    let mut k = 0;
                    while k < vb.len() && lex::is_ident(vb[k]) {
                        k += 1;
                    }
                    let vname = v[..k].to_owned();
                    let rest = v[k..].trim_start();
                    let fields = if rest.starts_with('{') {
                        let e = lex::matching(rest.as_bytes(), 0).unwrap_or(rest.len());
                        named_fields(&rest[1..e.saturating_sub(1)])
                    } else if rest.starts_with('(') {
                        let e = lex::matching(rest.as_bytes(), 0).unwrap_or(rest.len());
                        tuple_fields(&rest[1..e.saturating_sub(1)])
                    } else {
                        Vec::new()
                    };
                    records.push((Some(vname), fields));
                }
                j = end;
            }
            _ => {}
        }
        out.push(TypeDef { name, line, records });
        i = j.max(i + 1);
    }
    out
}

/// The code the rule reads in a source: comments, strings and `#[cfg(test)]` items blanked, line numbers kept.
fn code_of(text: &str) -> String {
    lex::without_test_items(&code_only(text))
}

/// The names in `impl … FactValue for <Name> {}`.
fn value_types(code: &str) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("FactValue for ").map(|k| k + from) {
        let rest = &code[at + "FactValue for ".len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let preceded_by_impl = code[..at].trim_end().ends_with("impl") || code[..at].trim_end().ends_with('>');
        if !name.is_empty() && preceded_by_impl {
            out.insert(name);
        }
        from = at + 1;
    }
    out
}

/// The base name of a type path: `ngfxe_desc::Fact<u8>` → `Fact`.
fn base_name(ty: &str) -> &str {
    let head = ty.split('<').next().unwrap_or(ty).trim();
    head.rsplit("::").next().unwrap_or(head).trim()
}

/// The generic arguments of `Name<…>`, if any.
fn generic_arg(ty: &str) -> Option<&str> {
    let open = ty.find('<')?;
    let end = lex::matching(ty.as_bytes(), open)?;
    Some(&ty[open + 1..end - 1])
}

/// The core types of a field type after peeling references, slices, arrays, tuples and `Option`.
fn cores(ty: &str) -> Vec<String> {
    let ty = ty.trim();
    if let Some(rest) = ty.strip_prefix('&') {
        let mut rest = rest.trim_start();
        if let Some(r) = rest.strip_prefix('\'') {
            let n = r
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(r.len());
            rest = r[n..].trim_start();
        }
        let rest = rest.strip_prefix("mut ").unwrap_or(rest);
        return cores(rest);
    }
    if ty.starts_with('[') {
        let end = lex::matching(ty.as_bytes(), 0).unwrap_or(ty.len());
        let inner = &ty[1..end.saturating_sub(1)];
        let elem = inner.split(';').next().unwrap_or(inner);
        return cores(elem);
    }
    if ty.starts_with('(') {
        let end = lex::matching(ty.as_bytes(), 0).unwrap_or(ty.len());
        return split_top(&ty[1..end.saturating_sub(1)])
            .iter()
            .flat_map(|t| cores(t))
            .collect();
    }
    if base_name(ty) == "Option"
        && let Some(arg) = generic_arg(ty)
    {
        return cores(arg);
    }
    vec![ty.to_owned()]
}

/// Every `type Name = Ty;` in `code` (a type alias, or an associated type): the name and the aliased type.
fn aliases(code: &str) -> Vec<(String, String)> {
    let b = code.as_bytes();
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("type").map(|k| k + from) {
        from = at + 4;
        let before_ok = at == 0 || !lex::is_ident(b[at - 1]);
        let after_ok = b.get(at + 4).is_some_and(u8::is_ascii_whitespace);
        if !(before_ok && after_ok) {
            continue;
        }
        let rest = &code[at + 4..];
        let name: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let (Some(eq), Some(semi)) = (rest.find('='), rest.find(';')) else {
            continue;
        };
        if !name.is_empty() && eq < semi {
            out.push((name, normalize(&rest[eq + 1..semi])));
        }
    }
    out
}

/// Grows `values` and `facts` through the aliases: an alias of a fact type is a fact type, an alias whose type
/// reaches a value type is a value type (to a fixpoint, so alias chains resolve).
fn resolve_aliases(all: &[(String, String)], values: &mut BTreeSet<String>, facts: &mut BTreeSet<String>) {
    for _ in 0..=all.len() {
        let before = (values.len(), facts.len());
        for (name, ty) in all {
            let base = base_name(ty);
            let is_fact = facts.contains(base)
                || (base == "Option" && generic_arg(ty).is_some_and(|a| facts.contains(base_name(a))));
            if is_fact {
                facts.insert(name.clone());
            } else if cores(ty).iter().any(|c| values.contains(base_name(c))) {
                values.insert(name.clone());
            }
        }
        if (values.len(), facts.len()) == before {
            break;
        }
    }
}

/// Why a field is a bare hardware value, or `None` when it passes. `facts` holds `Fact` and its aliases.
fn verdict(field: &Field, values: &BTreeSet<String>, facts: &BTreeSet<String>) -> Option<String> {
    let ty = field.ty.as_str();
    if facts.contains(base_name(ty)) {
        return None;
    }
    if base_name(ty) == "Option" && generic_arg(ty).is_some_and(|a| facts.contains(base_name(a))) {
        return None;
    }
    let cores = cores(ty);
    if field.name.as_deref().is_some_and(|n| LABELS.contains(&n)) && cores.iter().all(|c| base_name(c) == "str") {
        return None;
    }
    for c in &cores {
        let name = base_name(c);
        if name == "Ev" || facts.contains(name) {
            continue;
        }
        if PRIMITIVES.contains(&name) {
            return Some(format!("the primitive `{ty}`"));
        }
        if values.contains(name) {
            return Some(format!("the value type `{ty}` outside `Fact<…>`"));
        }
    }
    None
}

/// The digest impls' findings in `code` (comments and strings blanked): `(line, message)`, and how many impls there are.
fn digest_impls(code: &str) -> (Vec<(usize, String)>, usize) {
    let b = code.as_bytes();
    let line_of = |at: usize| code[..at].bytes().filter(|&c| c == b'\n').count() + 1;
    let mut out = Vec::new();
    let mut impls = 0;
    for trait_name in ["DigestRecord for ", "MachineDigest for "] {
        let mut from = 0;
        while let Some(at) = code[from..].find(trait_name).map(|k| k + from) {
            from = at + trait_name.len();
            if !code[..at].trim_end().ends_with("impl") && !code[..at].trim_end().ends_with('>') {
                continue;
            }
            let ty: String = code[from..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            let Some(open) = code[from..].find('{').map(|k| k + from) else {
                continue;
            };
            let end = lex::matching(b, open).unwrap_or(b.len());
            impls += 1;
            let body = &code[open..end];
            if let Some(k) = body.find("..") {
                out.push((
                    line_of(open + k),
                    format!(
                        "impl {trait_name}{ty}: a `..` in a digest impl -- destructure every field, so a field added fails \
                         to compile until the impl writes it or skips it"
                    ),
                ));
            }
            // `name: _` — a named field skipped
            let bb = body.as_bytes();
            let mut i = 0;
            while let Some(k) = body[i..].find(':').map(|k| k + i) {
                i = k + 1;
                if bb.get(k + 1) == Some(&b':') || (k > 0 && bb[k - 1] == b':') {
                    i = k + 2;
                    continue;
                }
                let after = body[k + 1..].trim_start();
                let skipped =
                    after.starts_with('_') && !after[1..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_');
                if !skipped {
                    continue;
                }
                let before = body[..k].trim_end();
                let name: String = before
                    .chars()
                    .rev()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                if name.is_empty()
                    || DIGEST_SKIPS.contains(&name.as_str())
                    || DIGEST_SKIPS_OF.contains(&format!("{ty}.{name}").as_str())
                {
                    continue;
                }
                out.push((
                    line_of(open + k),
                    format!(
                        "{ty}.{name}: a digest impl skips a field that is neither a label nor evidence -- write it under \
                         a key (a value reaches the digest), or say in xtask's DIGEST_SKIPS why it documents one"
                    ),
                ));
            }
        }
    }
    // the tables: `digest_fields!(<Type> { … } skip { a, b })`
    let mut from = 0;
    while let Some(at) = code[from..].find("digest_fields!(").map(|k| k + from) {
        from = at + "digest_fields!(".len();
        let Some(end) = lex::matching(b, from - 1) else {
            continue;
        };
        impls += 1;
        let inner = &code[from..end - 1];
        let ty: String = inner
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        let Some(skip) = inner.rfind("skip") else {
            continue;
        };
        let names = inner[skip + 4..].trim().trim_start_matches('{').trim_end_matches('}');
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            if DIGEST_SKIPS.contains(&name) || DIGEST_SKIPS_OF.contains(&format!("{ty}.{name}").as_str()) {
                continue;
            }
            out.push((
                line_of(from + skip),
                format!(
                    "{ty}.{name}: a digest table skips a field that is neither a label nor evidence -- write it under a \
                     key (a value reaches the digest), or say in xtask's DIGEST_SKIPS why it documents one"
                ),
            ));
        }
    }
    (out, impls)
}

/// Every finding in a set of sources `(path, text)`: `(path, line, message)`.
fn scan(sources: &[(String, String)]) -> (Vec<(String, usize, String)>, usize, usize) {
    let codes: Vec<(String, String)> = sources.iter().map(|(p, t)| (p.clone(), code_of(t))).collect();
    let mut values: BTreeSet<String> = PRIMITIVES.iter().map(|s| (*s).to_owned()).collect();
    for (_, code) in &codes {
        values.extend(value_types(code));
    }
    let mut facts: BTreeSet<String> = BTreeSet::from([String::from("Fact")]);
    let all_aliases: Vec<(String, String)> = codes.iter().flat_map(|(_, code)| aliases(code)).collect();
    resolve_aliases(&all_aliases, &mut values, &mut facts);
    let mut findings = Vec::new();
    let (mut types, mut fields) = (0usize, 0usize);
    for (path, code) in &codes {
        for (line, msg) in digest_impls(code).0 {
            findings.push((path.clone(), line, msg));
        }
        for def in type_defs(code) {
            if values.contains(&def.name) {
                continue;
            }
            types += 1;
            for (variant, record) in &def.records {
                let fact_record = record
                    .iter()
                    .any(|f| f.name.as_deref() == Some("ev") && base_name(&f.ty) == "Ev");
                for (k, f) in record.iter().enumerate() {
                    fields += 1;
                    if fact_record {
                        continue;
                    }
                    if let Some(why) = verdict(f, &values, &facts) {
                        let at = match (variant, &f.name) {
                            (Some(v), Some(n)) => format!("{}::{v}.{n}", def.name),
                            (Some(v), None) => format!("{}::{v}.{k}", def.name),
                            (None, Some(n)) => format!("{}.{n}", def.name),
                            (None, None) => format!("{}.{k}", def.name),
                        };
                        findings.push((
                            path.clone(),
                            def.line,
                            format!(
                                "{at}: a bare hardware value, {why} -- make it a Fact<…>, or give the record an \
                                 `ev: Ev` (src/emulator/libs/phones/ngfxe-desc/README.md, check-facts)"
                            ),
                        ));
                    }
                }
            }
        }
    }
    (findings, types, fields)
}

pub(crate) fn check(root: &Path) -> Result<Report> {
    let mut r = Report::new("check-facts");
    let keep = |p: &str| p.ends_with(".rs") && !MACHINERY.contains(&p) && SCOPE.iter().any(|g| glob_match(g, p));
    let sources: Vec<(String, String)> = files_where(root, Source::Worktree, keep)?
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.data).into_owned()))
        .collect();
    let (findings, types, fields) = scan(&sources);
    for (path, line, msg) in findings {
        r.fail(format!("{path}:{line}: {msg}"));
    }
    let impls: usize = sources.iter().map(|(_, t)| digest_impls(&code_of(t)).1).sum();
    r.note(format!(
        "{} sources, {types} descriptor types, {fields} fields checked; {impls} machine-digest impls",
        sources.len()
    ));
    if types == 0 {
        r.fail("no descriptor type found: the scope or the parser is broken");
    }
    if impls == 0 {
        r.fail("no machine-digest impl found (ngfxe_desc::digest): the scope or the parser is broken");
    }
    Ok(r)
}

/// The rule can fail, and passes what it must.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-facts --self-test");
    let one = |src: &str| scan(&[(String::from("t.rs"), src.to_owned())]).0;
    let bad = [
        "pub struct A { pub x: u32 }",
        "pub struct A { pub pin: &'static str }",
        "pub struct V { pub a: u8 }\nimpl FactValue for V {}\npub struct A { pub v: V }",
        "pub struct A { pub x: Option<u16> }",
        "pub struct A { pub xs: &'static [u16] }",
        "pub enum E { X { a: u8 }, Y }",
        "pub enum E { X(u32) }",
        "pub struct T(pub u32);",
        "pub struct A { pub hw: [u8; 4] }",
        "pub struct A { pub id: u32 }",
        "pub struct A { #[doc = \"x\"] pub(crate) pair: (u8, Ev) }",
        "pub struct V(u8);\nimpl FactValue for V {}\npub struct A { pub v: &'static [V] }",
        "type Hz = u32;\npub struct A { pub hz: Hz }",
        "type Hz = u32;\ntype Rate = Hz;\npub struct A { pub r: &'static [Rate] }",
        // the machine digest's impls: a rest pattern, a value skipped, a board's value skipped on another type
        "impl DigestRecord for A { fn entries(&self, w: &mut W<'_>) { let A { x, .. } = self; w.field(\"x\", x); } }",
        "impl DigestRecord for A { fn entries(&self, w: &mut W<'_>) { let A { x: _, title: _ } = self; } }",
        "impl DigestRecord for E { fn entries(&self, w: &mut W<'_>) { match self { E::V { base: _ } => w.variant(\"v\") } } }",
        "impl MachineDigest for A { fn digest(&self, k: Key, w: &mut W<'_>) { let A { hwid: _, y } = self; } }",
        "digest_fields!(A { x => \"x\" } skip { title, base });",
        // a test's items are passed over, and nothing after them
        "#[cfg(test)]\nmod tests { use super::*; }\npub struct A { pub x: u32 }",
        "#[cfg(test)]\nconst N: [u8; 2] = [1, 2];\npub struct A { pub x: u32 }",
        "#[cfg(feature = \"x\")]\npub struct A { pub x: u32 }",
    ];
    let good = [
        "pub struct A { pub x: Fact<u32> }",
        "pub struct A { pub x: Option<Fact<u32>>, pub y: ngfxe_desc::Fact<&'static str> }",
        "pub struct A { pub id: &'static str, pub title: &'static str, pub names: &'static [&'static str] }",
        "pub struct A { pub x: u32, pub ev: Ev }",
        "pub struct A { pub b: &'static B, pub bs: &'static [&'static B], pub k: Kind, pub o: Option<&'static B> }",
        "pub struct V { pub a: u8 }\nimpl FactValue for V {}",
        "pub enum K { A, B }",
        "pub struct A { pub bulletins: &'static [Ev] }",
        "// pub struct X { a: u8 }\nconst S: &str = \"struct X { a: u8 }\";",
        "pub enum E { X { a: u8, ev: Ev }, Y(Fact<u8>), Z(&'static B) }",
        "pub struct A { pub f: Fact<(u8, u8)> }",
        "type F = Fact<u32>;\npub struct A { pub f: F, pub g: Option<F> }",
        "type Hz = u32;\npub struct A { pub hz: Fact<Hz> }",
        "impl DigestRecord for A { fn entries(&self, w: &mut W<'_>) { let A { title: _, ev: _, x } = self; w.field(\"x\", x); } }",
        "impl DigestRecord for Board { fn entries(&self, w: &mut W<'_>) { let Board { id: _, hwid: _, legality: _, n } = self; } }",
        "impl DigestRecord for E { fn entries(&self, w: &mut W<'_>) { match self { E::U(_) => w.variant(\"u\"), E::K { ev: _, k } => {} } } }",
        "digest_fields!(A { x => \"x\", y => \"y\" } skip { title, ev });\ndigest_fields!(B { z => \"z\" });",
        // a unit test's own types
        "#[cfg(test)]\nmod tests {\n    struct Tally { facts: usize, unknown: usize }\n    enum E { X(u8) }\n}",
        "#[cfg(test)]\n#[derive(Debug)]\nstruct T { x: u32 }\npub struct A { pub x: Fact<u32> }",
    ];
    for s in bad {
        if one(s).is_empty() {
            r.fail(format!("not caught: {s:?}"));
        }
    }
    for s in good {
        let hits = one(s);
        if !hits.is_empty() {
            r.fail(format!(
                "wrongly rejected {s:?}: {}",
                hits.iter().map(|h| h.2.clone()).collect::<Vec<_>>().join("; ")
            ));
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::cores;

    #[test]
    fn peels() {
        assert_eq!(cores("&'static [(u16, Ev)]"), ["u16", "Ev"]);
        assert_eq!(cores("Option<&'static NorDie>"), ["NorDie"]);
        assert_eq!(cores("[u8; 2]"), ["u8"]);
    }
}
