// SPDX-License-Identifier: MPL-2.0

//! The gate and the developer commands of the ngfxe workspace. They run as `cargo xtask <command>`.
//!
//! Every command is a row of the command table ([`commands::COMMANDS`]): the usage, each command's help, the dispatch
//! and the options a command takes are read from it. Every check prints its findings one per line and returns a
//! [`util::report::Report`]. `validate` runs the steps of a tier and ends with the one line to read — `validate: N
//! passed, M failed, K skipped in T s` — never a piped exit code. Exit codes: 0 clean, 1 findings, 2 usage or internal
//! error.

#![allow(clippy::print_stdout, clippy::print_stderr)]

mod assets;
mod bench;
mod catalog;
mod checks;
mod commands;
mod corpus;
mod dsp;
mod gate;
mod r#gen;
mod linux;
mod metrics;
mod midlets;
mod new_product;
mod parity;
mod phonetools;
mod reports;
mod ship;
mod util;

use std::process::ExitCode;

fn main() -> ExitCode {
    // a build laid out by the counts starts the compiler through this program
    if let Some(code) = ship::counts::compiler() {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // a command's help (`--help`, `-h`) prints its entries of the usage and runs nothing
    if let Some(text) = commands::help(&args) {
        println!("{text}");
        return ExitCode::SUCCESS;
    }
    // a checkout without the assets' submodule is refused, in words, by every command but the hooks' and the usage
    if !matches!(
        args.first().map(String::as_str),
        None | Some("hooks" | "help" | "--help" | "-h")
    ) && let Some(why) = util::repos::missing_submodules(&util::tree::repo_root())
    {
        eprintln!("xtask: refused: {why}");
        return ExitCode::from(2);
    }
    commands::run(&args)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::Path;

    /// The modules at the crate's root (`src/<name>.rs`, a folder's file or a module of one command): their names.
    fn tops(src: &Path) -> BTreeSet<String> {
        std::fs::read_dir(src)
            .unwrap()
            .filter_map(|e| e.unwrap().file_name().to_str()?.strip_suffix(".rs").map(str::to_owned))
            .filter(|n| n != "main")
            .collect()
    }

    /// The root modules the code of `text` names (`crate::x::…`, and `use crate::{x::…, y}`), comments apart.
    fn named(text: &str, tops: &BTreeSet<String>) -> BTreeSet<String> {
        let code: String = text
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut out = BTreeSet::new();
        let mut rest = code.as_str();
        while let Some(at) = rest.find("crate::") {
            rest = &rest[at + "crate::".len()..];
            let mut firsts = Vec::new();
            if let Some(group) = rest.strip_prefix('{') {
                // a group's items, each its first segment, at the group's own depth
                let (mut depth, mut start) = (0, true);
                for (i, c) in group.char_indices() {
                    match c {
                        '{' => depth += 1,
                        '}' if depth == 0 => break,
                        '}' => depth -= 1,
                        ',' if depth == 0 => start = true,
                        c if start && !c.is_whitespace() => {
                            start = false;
                            firsts.push(&group[i..]);
                        }
                        _ => {}
                    }
                }
            } else {
                firsts.push(rest);
            }
            for f in firsts {
                let name: String = f
                    .trim_start_matches("r#")
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                if tops.contains(&name) {
                    out.insert(name);
                }
            }
        }
        out
    }

    /// xtask's folders, and its modules of one command, name each other one way: no two import each other, directly
    /// or round a longer loop, so each sits above what it reads -- `util` under everything, the gate (validate,
    /// check-scopes) over the checks, generators and builds it runs. What a caller hands down is a parameter
    /// (`gen crates` takes the web build's modules). The command table names every module and is named back where a
    /// usage is printed: it is the crate's root's, apart. A doc comment may name a module above it; the code may not.
    #[test]
    fn the_folders_name_each_other_one_way() {
        let src = crate::util::tree::repo_root().join("tools").join("xtask").join("src");
        let tops = tops(&src);
        let mut edges: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        let mut todo = vec![src.clone()];
        while let Some(dir) = todo.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    todo.push(path);
                    continue;
                }
                let rel = path.strip_prefix(&src).unwrap();
                let first = rel
                    .components()
                    .next()
                    .unwrap()
                    .as_os_str()
                    .to_string_lossy()
                    .into_owned();
                let me = first.strip_suffix(".rs").unwrap_or(&first).to_owned();
                if me == "main" || me == "commands" || path.extension().is_none_or(|e| e != "rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for to in named(&text, &tops) {
                    if to != me && to != "commands" {
                        edges.entry(me.clone()).or_default().insert(to);
                    }
                }
            }
        }
        // a loop: a module that reaches itself again through the others
        fn reach(
            from: &str,
            edges: &BTreeMap<String, BTreeSet<String>>,
            path: &mut Vec<String>,
        ) -> Option<Vec<String>> {
            for to in edges.get(from).into_iter().flatten() {
                if path.first() == Some(to) {
                    let mut l = path.clone();
                    l.push(to.clone());
                    return Some(l);
                }
                if !path.contains(to) {
                    path.push(to.clone());
                    if let Some(l) = reach(to, edges, path) {
                        return Some(l);
                    }
                    path.pop();
                }
            }
            None
        }
        assert!(edges.len() > 10, "{edges:?}");
        for m in edges.keys() {
            let loop_ = reach(m, &edges, &mut vec![m.clone()]);
            assert!(
                loop_.is_none(),
                "a loop of imports: {}",
                loop_.unwrap_or_default().join(" -> ")
            );
        }
    }
}
