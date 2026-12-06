// SPDX-License-Identifier: MPL-2.0

//! A command's own arguments read: whether an option is there ([`has`]) and the value after one ([`value`]). Which
//! options a command takes is its usage's (`crate::commands`): the dispatcher refuses any other before the command
//! runs, so a command reads only the options it names.

/// Whether the option `name` is among `args` (`--check`, `--staged`).
pub(crate) fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// The value after the option `name` in `args` (`--out DIR`), when both are there: the first occurrence's.
pub(crate) fn value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|k| args.get(k + 1))
        .map(String::as_str)
}

#[cfg(test)]
mod tests {
    use super::{has, value};

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn an_option_and_its_value() {
        let a = args(&["build", "--out", "DIR", "--check", "--out", "OTHER"]);
        assert!(has(&a, "--check") && !has(&a, "--che"));
        assert_eq!(value(&a, "--out"), Some("DIR"));
        assert_eq!(value(&a, "--check"), Some("--out"));
        assert_eq!(value(&args(&["--out"]), "--out"), None);
        assert_eq!(value(&a, "--tag"), None);
    }
}
