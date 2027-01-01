// SPDX-License-Identifier: MPL-2.0

//! `check-send` (the Send rule): the machine crates hold nothing that would stop the session from moving to its thread.
//!
//! Scanned: `src/` of every crate of every layer **but those [`OUTSIDE_A_SESSION`] names** (the tools track, the
//! session's protocol, the host, the app libraries, the apps, the dev packages), comments, strings and `#[cfg(test)]`
//! modules left out. The machine's layers are the complement, never a list, so a new layer is scanned from its first
//! crate. [`OUTSIDE`] names the crates of the scanned layers that never enter a session.
//!
//! Refused: `Rc`, `RefCell` and an `rc::` path, and an owned trait object (`Box<dyn …>`, `Arc<dyn …>`) that is not
//! `Send`. An object is `Send` when its bounds name `Send`, or when **its trait carries `Send`** ([`send_traits`]:
//! declared over `Send` or over another such trait, as `trait ReadAt: MaybeSendSync`) — in the scanned sources, or in
//! the tools track (`fw-*`), whose traits a machine crate implements: read for that alone, never scanned.
//! Borrowed trait objects (`&mut dyn Device`) pass. The type-level half, `assert_impl_all!(Session: Send)`, lives in
//! `ngfxe-emu-session`.
//!
//! **Does not see**: a type that is not `Send` under another name (a raw pointer, a `Cell`, a third-party handle) —
//! the type-level assertion holds those for what the session owns; and which of two traits of one name an object
//! names (traits are told apart by name, not by path).
//!
//! **An item gated to wasm32 alone** (`#[cfg(target_arch = "wasm32")]`) is not scanned for `Send`: there the session
//! lives in its worker's one thread, and the DSP translator holds the engine's handles (`Send` natively only, by a cfg
//! on the bound, no `unsafe impl`). `Rc` and `RefCell` stay refused there. A trait declared twice under a `cfg` carries
//! `Send` when one declaration does (the native `MaybeSend`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;

use crate::util::lex;
use crate::util::lex::code_only;
use crate::util::policy;
use crate::util::{report::Report, tree::Source, tree::files_where};

use crate::util::report::Check;

/// `check-send`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-send", check, self_test);

/// The tools track, as a layer pattern.
const TOOLS: &str = "fw-*";

/// The layers whose crates never end up inside a session, as layer patterns (`fw-*`: a family): the tools track (the
/// tools-track rule: its crates the machine links are vocabulary and image facts, held by the tools' own rules); the
/// protocol's values, which cross the session's edge as they are; the host services and adapters, the app libraries and
/// the apps, which hold a session from outside; the dev packages. **Every other layer is the machine's** and is
/// scanned.
pub(crate) const OUTSIDE_A_SESSION: &[&str] = &[
    TOOLS,
    "proto",
    "host-services",
    "host-adapters",
    "app-lib",
    "apps",
    "dev",
];

/// Whether a layer's crates are scanned: every layer [`OUTSIDE_A_SESSION`] does not name.
pub(crate) fn in_a_session(layer: &str) -> bool {
    !OUTSIDE_A_SESSION.iter().any(|p| policy::layer_matches(p, layer))
}

/// Crates of the scanned layers that never enter a session: the PC's engines (`wire`) run at the cable's far end, beside
/// the session in the app or the host link, single-threaded by design (`ngfxe_pc::io`'s counted handles).
pub(crate) const OUTSIDE: &[&str] = &["ngfxe-pc"];

pub(crate) fn check(root: &Path) -> Result<Report> {
    let pol = policy::load(root)?;
    let mut r = Report::new("check-send");
    let mut layers = BTreeSet::new();
    let mut sources: Vec<(String, String)> = Vec::new();
    let mut tools: Vec<String> = Vec::new();
    for f in files_where(root, Source::Worktree, |p| p.ends_with(".rs"))? {
        // a crate's library source: `src/<product>/apps/<crate>/src/…` or `src/<product>/libs/<group>/<crate>/src/…`
        let parts: Vec<&str> = f.path.split('/').collect();
        let krate = match parts.as_slice() {
            ["src", _, "apps", krate, "src", ..] | ["src", _, "libs", _, krate, "src", ..] => *krate,
            _ => continue,
        };
        if !f.path.ends_with(".rs") {
            continue;
        }
        let layer = pol.crates.get(krate).and_then(|v| v.first());
        if layer.is_some_and(|l| policy::layer_matches(TOOLS, l)) {
            tools.push(String::from_utf8_lossy(&f.data).into_owned());
            continue;
        }
        let Some(layer) = layer.filter(|l| in_a_session(l) && !OUTSIDE.contains(&krate)) else {
            continue;
        };
        layers.insert(layer.clone());
        let text = String::from_utf8_lossy(&f.data).into_owned();
        sources.push((f.path, text));
    }
    let traits = send_traits(sources.iter().map(|(_, t)| t).chain(&tools).map(String::as_str));
    for (path, text) in &sources {
        for (line, msg) in scan(text, &traits) {
            r.fail(format!("{path}:{line}: {msg} (the Send rule)"));
        }
    }
    r.note(format!(
        "{} machine source files scanned, of {} layers (every layer but {}); {} traits carry `Send` themselves",
        sources.len(),
        layers.len(),
        OUTSIDE_A_SESSION.join(", "),
        traits.len()
    ));
    Ok(r)
}

/// The traits of `sources` that carry `Send` themselves: declared `trait Name: … Send …`, or over another
/// such trait, to a fixed point. By name; a trait declared more than once carries it when one declaration does.
pub(crate) fn send_traits<'a>(sources: impl Iterator<Item = &'a str>) -> BTreeSet<String> {
    // every declared trait with the identifiers of its supertrait list
    let mut over: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for src in sources {
        let code = lex::without_test_modules(&code_only(src));
        let b = code.as_bytes();
        let mut i = 0;
        while let Some(at) = code[i..].find("trait").map(|k| k + i) {
            i = at + 5;
            let word = (at == 0 || !lex::is_ident(b[at - 1])) && b.get(i).is_some_and(u8::is_ascii_whitespace);
            if !word {
                continue;
            }
            let rest = code[i..].trim_start();
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if name.is_empty() {
                continue;
            }
            // past the generics, to the `:` that opens the supertraits — or to the body, a `where` or a `;` (none)
            let mut tail = &rest[name.len()..];
            if tail.trim_start().starts_with('<') {
                let mut depth = 0i32;
                let end = tail
                    .char_indices()
                    .find(|(_, c)| {
                        match c {
                            '<' => depth += 1,
                            '>' => depth -= 1,
                            _ => {}
                        }
                        depth == 0 && *c == '>'
                    })
                    .map_or(tail.len(), |(k, _)| k + 1);
                tail = &tail[end..];
            }
            let Some(bounds) = tail.trim_start().strip_prefix(':') else {
                over.entry(name).or_default();
                continue;
            };
            let end = bounds
                .find(['{', ';'])
                .into_iter()
                .chain(bounds.find(" where "))
                .chain(bounds.find("\nwhere"))
                .min()
                .unwrap_or(bounds.len());
            let words = bounds[..end]
                .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .filter(|w| !w.is_empty())
                .map(str::to_owned);
            over.entry(name).or_default().extend(words);
        }
    }
    let mut send: BTreeSet<String> = BTreeSet::new();
    loop {
        let more: Vec<String> = over
            .iter()
            .filter(|(name, sup)| !send.contains(*name) && sup.iter().any(|s| s == "Send" || send.contains(s)))
            .map(|(name, _)| name.clone())
            .collect();
        if more.is_empty() {
            return send;
        }
        send.extend(more);
    }
}

/// The attribute that gates an item to wasm32 alone.
const WASM32_ONLY: &str = "#[cfg(target_arch = \"wasm32\")]";

/// The spans `[start, end)` of the items `src` gates to wasm32 alone ([`WASM32_ONLY`]): from the attribute to the item's
/// `;`, or through its brace-matched body (on `code`, its comments and strings blanked).
fn wasm32_items(src: &str, code: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(at) = src[from..].find(WASM32_ONLY).map(|i| i + from) {
        let body = at + WASM32_ONLY.len();
        let semi = code[body..].find(';').map(|i| i + body);
        let brace = code[body..].find('{').map(|i| i + body);
        let end = match (semi, brace) {
            (Some(s), Some(o)) if s < o => s + 1,
            (Some(s), None) => s + 1,
            (_, Some(o)) => {
                let mut depth = 0usize;
                let mut end = code.len();
                for (i, b) in code.as_bytes().iter().enumerate().skip(o) {
                    match b {
                        b'{' => depth += 1,
                        b'}' => {
                            depth -= 1;
                            if depth == 0 {
                                end = i + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                end
            }
            (None, None) => code.len(),
        };
        spans.push((at, end));
        from = end.max(at + 1);
    }
    spans
}

/// The findings for one source text: (line, message). `traits`: the traits that carry `Send` themselves
/// ([`send_traits`]).
pub(crate) fn scan(src: &str, traits: &BTreeSet<String>) -> Vec<(usize, String)> {
    let code = lex::without_test_modules(&code_only(src));
    let wasm32 = wasm32_items(src, &code);
    let in_wasm32 = |i: usize| wasm32.iter().any(|&(a, b)| (a..b).contains(&i));
    let b = code.as_bytes();
    let line_of = |i: usize| code[..i].bytes().filter(|&c| c == b'\n').count() + 1;
    let mut out = Vec::new();
    // identifiers
    let mut i = 0;
    while i < b.len() {
        if lex::is_ident(b[i]) && (i == 0 || !lex::is_ident(b[i - 1])) {
            let mut j = i;
            while j < b.len() && lex::is_ident(b[j]) {
                j += 1;
            }
            let word = &code[i..j];
            match word {
                "Rc" => out.push((
                    line_of(i),
                    "`Rc` is not `Send`: use `Arc` or plain ownership".to_owned(),
                )),
                "RefCell" => out.push((
                    line_of(i),
                    "`RefCell` is not `Sync`/`Send`-safe shared state".to_owned(),
                )),
                "rc" if code[j..].starts_with("::") => {
                    out.push((line_of(i), "an `rc::` path (`Rc`/`Weak`) is not `Send`".to_owned()));
                }
                "Box" | "Arc" if !in_wasm32(i) => {
                    let rest = code[j..].trim_start();
                    if let Some(after) = rest.strip_prefix('<')
                        && after.trim_start().starts_with("dyn")
                        && !bounds_name_send(after)
                        && !object_trait(after).is_some_and(|t| traits.contains(t))
                    {
                        out.push((
                            line_of(i),
                            format!("`{word}<dyn …>` without `+ Send` (and its trait is not declared over `Send`)"),
                        ));
                    }
                }
                _ => {}
            }
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// The trait an object type names — `text` starts at `dyn` —: the last segment of its first path (`dyn a::Reads + 'a`
/// is `Reads`; a `for<'a>` before it is passed over). Its generic arguments are not its name.
fn object_trait(text: &str) -> Option<&str> {
    let mut t = text.trim_start().strip_prefix("dyn")?.trim_start();
    if let Some(rest) = t.strip_prefix("for") {
        let close = rest.find('>')?;
        t = rest[close + 1..].trim_start();
    }
    let end = t
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
        .unwrap_or(t.len());
    t[..end].rsplit("::").next().filter(|n| !n.is_empty())
}

/// Whether the generic argument that starts `text` (just after `<`) names `Send` at its own level.
fn bounds_name_send(text: &str) -> bool {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut end = b.len();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'-' if b.get(i + 1) == Some(&b'>') => i += 1, // `->` is not a closing angle
            b'<' | b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'>' => {
                if depth == 0 {
                    end = i;
                    break;
                }
                depth -= 1;
            }
            b',' | b';' | b'{' if depth == 0 => {
                end = i;
                break;
            }
            _ => {}
        }
        i += 1;
    }
    let arg = &text[..end];
    arg.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .any(|w| w == "Send")
}

/// Negative controls: each refused form is found at its line and the allowed forms pass; an object of a trait declared
/// over `Send` — directly, through another trait, under a `cfg` — passes and one of a trait that is not does not; and
/// a layer is the machine's unless it is named outside — the observers' layer, the leaves', one the table gains later.
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-send --self-test");
    for (layer, want) in [
        ("emu-framework", true),
        ("instruments", true),
        ("base", true),
        ("nodes", true),
        ("a-layer-of-later", true),
        ("fw-domain", false),
        ("fw-facade", false),
        ("proto", false),
        ("host-adapters", false),
        ("host-services", false),
        ("app-lib", false),
        ("apps", false),
        ("dev", false),
    ] {
        if in_a_session(layer) != want {
            r.fail(format!(
                "the layer `{layer}`: expected {}",
                if want { "scanned" } else { "outside a session" }
            ));
        }
    }
    let src = "use std::rc::Rc;\n\
               struct A { x: RefCell<u8> }\n\
               struct B { f: Box<dyn Fn(u8) -> u8> }\n\
               struct C { f: Box<dyn Fn(u8) -> u8 + Send> }\n\
               struct D { d: Arc<dyn Device + Send + Sync> }\n\
               fn e(d: &mut dyn Device) {}\n\
               // Rc in a comment\n\
               const S: &str = \"RefCell in a string\";\n\
               struct F { v: Vec<Box<dyn Probe>> }\n\
               struct G { a: Arc<u8> }\n\
               #[cfg(test)]\n\
               mod tests { use std::cell::RefCell; }\n\
               #[cfg(target_arch = \"wasm32\")]\n\
               pub type H = Box<dyn Blocks<Fab>>;\n\
               #[cfg(not(target_arch = \"wasm32\"))]\n\
               pub type I = Box<dyn Blocks<Fab>>;\n\
               #[cfg(target_arch = \"wasm32\")]\n\
               struct J { r: RefCell<u8> }\n";
    let got: Vec<usize> = scan(src, &BTreeSet::new()).into_iter().map(|(l, _)| l).collect();
    let want = vec![1, 1, 2, 3, 9, 16, 18];
    if got != want {
        r.fail(format!("expected findings at lines {want:?}, got {got:?}"));
    }
    // a trait that carries `Send` itself: its objects are `Send` without the bound written again
    let decls = "#[cfg(not(target_arch = \"wasm32\"))]\n\
                 pub trait MaybeSend: Send {}\n\
                 #[cfg(target_arch = \"wasm32\")]\n\
                 pub trait MaybeSend {}\n\
                 pub trait MaybeSendSync: Send + Sync {}\n\
                 pub trait Reads: MaybeSendSync { fn len(&self) -> u64; }\n\
                 pub trait Xform<T>: Reads + core::fmt::Debug where T: Copy { fn id(&self) -> T; }\n\
                 pub trait Probe { fn poke(&mut self); }\n\
                 pub trait Late: Probe {}\n\
                 // trait Quiet: Send {}\n\
                 #[cfg(test)]\n\
                 mod tests { trait Mock: Send {} }\n";
    let traits = send_traits([decls, "pub trait Blocks<F>: Send { fn at(&self) -> F; }"].into_iter());
    let named: Vec<&str> = traits.iter().map(String::as_str).collect();
    if named != ["Blocks", "MaybeSend", "MaybeSendSync", "Reads", "Xform"] {
        r.fail(format!("the traits over `Send`: {named:?}"));
    }
    let uses = "pub type Source = alloc::sync::Arc<dyn Reads>;\n\
                struct K { x: Arc<dyn Xform<u8>> }\n\
                struct L { p: Box<dyn Probe> }\n\
                struct M { p: Box<dyn Late + 'static> }\n\
                struct N { r: Box<dyn io::Reads + 'static> }\n\
                struct O { f: Box<dyn Fn(Reads) -> u8> }\n\
                struct P { q: Arc<dyn Quiet> }\n\
                struct Q { b: Box<dyn for<'a> Blocks<&'a u8>> }\n";
    let got: Vec<usize> = scan(uses, &traits).into_iter().map(|(l, _)| l).collect();
    let want = vec![3, 4, 6, 7];
    if got != want {
        r.fail(format!(
            "objects of traits over `Send`: expected findings at lines {want:?}, got {got:?}"
        ));
    }
    r
}
