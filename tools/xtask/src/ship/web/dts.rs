// SPDX-License-Identifier: MPL-2.0

//! The wasm modules' declarations held to their exports. `build` binds each module without TypeScript, and the pages
//! type-check against hand-written declarations committed beside the glue (`<out_name>.d.ts`). Here wasm-bindgen binds
//! the module again, declarations only, and the two are compared by export: each function, class and method
//! (constructors and static ones included) with its parameter count. Never by text: wasm-bindgen's types are looser,
//! and the hand-written ones may declare helper types. The glue's own exports (`init`, `initSync`) and every class's
//! `free` and `[Symbol.dispose]` are not compared; declarations that re-export a sibling module
//! (`export * from "./<name>.js"`, as an LLE module does the plain one's) declare what it does. A difference fails
//! the build, named.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail};

/// What a module's declarations export, one line each: `fn name/N`, `class Name`, `Name.method/N` (`Name.new/N` the
/// constructor's, `Name.static method/N` a static one's), `N` the parameters.
pub(crate) fn exports(dts: &str) -> BTreeSet<String> {
    let text = strip_comments(dts);
    let mut out = BTreeSet::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("export ") {
        rest = &rest[at + "export ".len()..];
        let head = rest.trim_start();
        let head = head.strip_prefix("declare ").unwrap_or(head);
        if let Some(f) = head.strip_prefix("function ") {
            let f = f.trim_start();
            let name = ident(f);
            if !GLUE.contains(&name)
                && let Some(n) = arity(&f[name.len()..])
            {
                out.insert(format!("fn {name}/{n}"));
            }
        } else if let Some(c) = head.strip_prefix("class ") {
            let name = ident(c);
            out.insert(format!("class {name}"));
            if let Some(body) = block(c) {
                members(name, body, &mut out);
            }
        }
    }
    out
}

/// The glue's own exports, the same in every module: not the module's.
const GLUE: [&str; 3] = ["init", "initSync", "default"];

/// The members every class has: not compared.
const EVERY_CLASS: [&str; 2] = ["free", "[Symbol.dispose]"];

/// `dts` without its comments (`/* … */`, `// …`), strings left as they are.
fn strip_comments(dts: &str) -> String {
    let mut out = String::with_capacity(dts.len());
    let mut it = dts.char_indices().peekable();
    while let Some((_, c)) = it.next() {
        match (c, it.peek().map(|(_, n)| *n)) {
            ('/', Some('*')) => {
                it.next();
                let mut last = ' ';
                for (_, c) in it.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            ('/', Some('/')) => {
                for (_, c) in it.by_ref() {
                    if c == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The identifier `s` starts with.
fn ident(s: &str) -> &str {
    let s = s.trim_start();
    let end = s
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '$'))
        .unwrap_or(s.len());
    &s[..end]
}

/// How many parameters the list `s` starts with has (`(a: A, b?: B)` → 2), at its first parenthesis; none where `s`
/// starts with none.
fn arity(s: &str) -> Option<usize> {
    let s = s.trim_start();
    let s = match s.strip_prefix('<') {
        // a generic function's type parameters first
        Some(_) => &s[closing(s, '<', '>')? + 1..],
        None => s,
    };
    let s = s.trim_start().strip_prefix('(')?;
    let mut depth = 0usize;
    let mut params = 0usize;
    // a parameter begun since the list's start or its last comma: a comma after the last one (Prettier's, in a list a
    // line each) begins none
    let mut open = false;
    let mut last = ' ';
    for c in s.chars() {
        match c {
            '(' | '[' | '{' | '<' => {
                depth += 1;
                open = true;
            }
            ')' if depth == 0 => return Some(params + usize::from(open)),
            // an arrow's `>` closes nothing
            '>' if last == '=' => {}
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                params += usize::from(open);
                open = false;
            }
            c if !c.is_whitespace() => open = true,
            _ => {}
        }
        last = c;
    }
    None
}

/// The sibling modules `dts` re-exports whole (`export * from "./<name>.js"`), by their names.
fn re_exports(dts: &str) -> Vec<String> {
    strip_comments(dts)
        .lines()
        .filter_map(|l| l.trim().strip_prefix("export * from "))
        .filter_map(|from| {
            let from = from.trim().trim_end_matches(';').trim().trim_matches(['"', '\'']);
            let name = from.strip_prefix("./")?;
            Some(name.strip_suffix(".js").unwrap_or(name).to_string())
        })
        .collect()
}

/// What committed declarations export, with the modules they re-export (`export * from "./<name>.js"`, a module of the
/// same folder, whose declarations `sibling` reads by its name) followed, each once (`seen`).
fn declared(
    dts: &str,
    sibling: &dyn Fn(&str) -> Result<String>,
    seen: &mut BTreeSet<String>,
) -> Result<BTreeSet<String>> {
    let mut out = exports(dts);
    for name in re_exports(dts) {
        if seen.insert(name.clone()) {
            out.extend(declared(&sibling(&name)?, sibling, seen)?);
        }
    }
    Ok(out)
}

/// Where the bracket `open` at `s`'s start is closed (`s` starts with `open`).
fn closing(s: &str, open: char, close: char) -> Option<usize> {
    let mut depth = 0usize;
    for (i, c) in s.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some(i);
            }
        }
    }
    None
}

/// The body of the class whose head `s` starts with: from its `{` to the matching `}`.
fn block(s: &str) -> Option<&str> {
    let at = s.find('{')?;
    let end = closing(&s[at..], '{', '}')?;
    Some(&s[at + 1..at + end])
}

/// A class body's methods into `out` (`Name.method/N`); fields, getters and setters are not methods.
fn members(class: &str, body: &str, out: &mut BTreeSet<String>) {
    let mut depth = 0usize;
    let mut member = String::new();
    let mut last = ' ';
    for c in body.chars() {
        match c {
            '(' | '[' | '{' | '<' => depth += 1,
            // an arrow's `>` closes nothing
            '>' if last == '=' => {}
            ')' | ']' | '}' | '>' => depth = depth.saturating_sub(1),
            _ => {}
        }
        last = c;
        if c == ';' && depth == 0 {
            method(class, member.trim(), out);
            member.clear();
        } else {
            member.push(c);
        }
    }
    method(class, member.trim(), out);
}

/// One member, a method's when it is one.
fn method(class: &str, m: &str, out: &mut BTreeSet<String>) {
    let m = m.strip_prefix("private ").unwrap_or(m);
    let (m, kind) = match m.strip_prefix("static ") {
        Some(r) => (r, "static "),
        None => (m, ""),
    };
    if m.starts_with("readonly ") || m.starts_with("get ") || m.starts_with("set ") {
        return;
    }
    let name = if m.starts_with("[Symbol.dispose]") {
        "[Symbol.dispose]"
    } else {
        ident(m)
    };
    if name.is_empty() || EVERY_CLASS.contains(&name) {
        return;
    }
    let after = &m[name.len()..];
    // a field (`name: T`, `name?: T`) is no method
    if !after.trim_start().starts_with(['(', '<']) {
        return;
    }
    if let Some(n) = arity(after) {
        let name = if name == "constructor" { "new" } else { name };
        out.insert(format!("{class}.{kind}{name}/{n}"));
    }
}

/// The differences between what `ours` declares and what wasm-bindgen's `theirs` does (`exports`), one line each, for
/// the module `name`.
pub(crate) fn differences(name: &str, ours: &BTreeSet<String>, theirs: &BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = theirs
        .difference(ours)
        .map(|e| format!("{name}.d.ts declares no `{e}`, which the module exports"))
        .collect();
    out.extend(
        ours.difference(theirs)
            .map(|e| format!("{name}.d.ts declares `{e}`, which the module does not export")),
    );
    out
}

/// The module `input` (cargo's `.wasm`) bound again with its declarations alone into `scratch`, and its committed
/// declarations, `committed`, compared with them: the differences, none when they agree.
pub(super) fn drift(
    bindgen: &Path,
    input: &Path,
    out_name: &str,
    scratch: &Path,
    committed: &Path,
) -> Result<Vec<String>> {
    std::fs::create_dir_all(scratch).with_context(|| format!("cannot create {}", scratch.display()))?;
    let status = Command::new(bindgen)
        .args(["--target", "web", "--out-dir"])
        .arg(scratch)
        .args(["--out-name", out_name])
        .arg(input)
        .status()
        .context("cannot run wasm-bindgen")?;
    if !status.success() {
        bail!("wasm-bindgen failed on {} (its declarations)", input.display());
    }
    let theirs_path = scratch.join(format!("{out_name}.d.ts"));
    let theirs =
        std::fs::read_to_string(&theirs_path).with_context(|| format!("cannot read {}", theirs_path.display()))?;
    let ours = std::fs::read_to_string(committed).with_context(|| format!("cannot read {}", committed.display()))?;
    // a module that re-exports another of its folder (an LLE module the plain one's) declares what that one does
    let dir = committed.parent().unwrap_or_else(|| Path::new("."));
    let sibling = |name: &str| -> Result<String> {
        let p = dir.join(format!("{name}.d.ts"));
        std::fs::read_to_string(&p).with_context(|| format!("cannot read {}", p.display()))
    };
    let ours = declared(&ours, &sibling, &mut BTreeSet::new())?;
    Ok(differences(out_name, &ours, &exports(&theirs)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const THEIRS: &str = r"/* tslint:disable */
export class CoreHandle {
  private constructor();
  free(): void;
  [Symbol.dispose](): void;
  pc_ident(): any;
  set_pc_hook(hook: Function | null | undefined): void;
  supply_sound(sha256: string, pcm?: Int16Array | null, frames?: Uint8Array | null): void;
  static make(a: number): CoreHandle;
  readonly links: number;
}
export function start(port: any): CoreHandle;
export function machine_behaviour(): number;
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;
export interface InitOutput { readonly memory: WebAssembly.Memory; }
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
";

    const OURS: &str = r"// a hand-written copy
/** What `init` accepts. */
export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;
export default function init(moduleOrPath?: InitInput): Promise<unknown>;
export function initSync(module: BufferSource): unknown;
export interface PcAnswer { fbus: Uint8Array; lines: string[] }
export class CoreHandle {
  private constructor();
  free(): void;
  /** the running phone (a comment with a ; and a (paren) */
  pc_ident(): { product: string; links: number } | undefined;
  set_pc_hook(hook: ((...args: never[]) => unknown) | null | undefined): void;
  supply_sound(sha256: string, pcm?: Int16Array | null, frames?: Uint8Array | null): void;
  static make(a: number): CoreHandle;
}
/** Starts the core. */
export function start(port: unknown): CoreHandle;
export function machine_behaviour(): number;
";

    #[test]
    fn a_declaration_exports_its_functions_classes_and_methods_by_their_parameters() {
        let e: Vec<String> = exports(OURS).into_iter().collect();
        assert_eq!(
            e,
            [
                "CoreHandle.new/0",
                "CoreHandle.pc_ident/0",
                "CoreHandle.set_pc_hook/1",
                "CoreHandle.static make/1",
                "CoreHandle.supply_sound/3",
                "class CoreHandle",
                "fn machine_behaviour/0",
                "fn start/1",
            ]
        );
        assert_eq!(
            exports(OURS),
            exports(THEIRS),
            "the same exports, whatever their types and comments"
        );
    }

    #[test]
    fn a_parameter_lists_trailing_comma_is_no_parameter() {
        // Prettier's shape of a long list, one parameter a line, a comma after the last
        let long = "export function build(\n  build: string,\n  names: string[],\n): Uint8Array;\nexport class \
                    VirtualPc {\n  exchange(\n    guest_ns: bigint,\n    held: number,\n  ): PcAnswer;\n}\n";
        let e: Vec<String> = exports(long).into_iter().collect();
        assert_eq!(e, ["VirtualPc.exchange/2", "class VirtualPc", "fn build/2"]);
    }

    #[test]
    fn a_module_that_re_exports_another_declares_what_that_one_does() {
        let lle = "// the core's exports, and one of its own\nexport * from \"./ngfxe_web_core.js\";\nexport { default } \
                   from \"./ngfxe_web_core.js\";\nexport function xlat_make(job: Uint8Array): Uint8Array;\n";
        let sibling = |name: &str| -> Result<String> {
            assert_eq!(name, "ngfxe_web_core");
            Ok(OURS.to_string())
        };
        let mut want = exports(THEIRS);
        want.insert("fn xlat_make/1".to_string());
        assert_eq!(declared(lle, &sibling, &mut BTreeSet::new()).expect("read"), want);
    }

    #[test]
    fn a_difference_is_named_both_ways() {
        let theirs = format!("{THEIRS}export function factory_revision(): number;\n");
        let ours = OURS.replace("supply_sound(sha256: string, pcm", "supply_sound(pcm");
        assert_eq!(
            differences("ngfxe_web_core", &exports(&ours), &exports(&theirs)),
            [
                "ngfxe_web_core.d.ts declares no `CoreHandle.supply_sound/3`, which the module exports",
                "ngfxe_web_core.d.ts declares no `fn factory_revision/0`, which the module exports",
                "ngfxe_web_core.d.ts declares `CoreHandle.supply_sound/2`, which the module does not export",
            ]
        );
        assert!(differences("ngfxe_web_core", &exports(OURS), &exports(THEIRS)).is_empty());
    }
}
