// SPDX-License-Identifier: MPL-2.0

//! The outcome of one check ([`Report`], the test kit's: the programs xtask starts print theirs in its words, and
//! xtask reads them back by it): its findings, its notes, or why it was skipped, each printed on a line of its own;
//! and a check as a command and as validate's rows ([`Check`]).

/// The outcome of one check, the test kit's (`ngfxe_testkit::report`): its findings, notes, or the reason it was
/// skipped, its lines written and read back by one protocol, printed by the command that made it.
pub(crate) use ngfxe_testkit::report::Report;

/// A report printed by the command that made it: its lines on the standard output (a library never prints, so this is
/// xtask's, not the test kit's).
pub(crate) trait Print {
    /// Prints the findings and a closing line; whether the check passed (a skip passes).
    fn print(&self) -> bool;
}

impl Print for Report {
    fn print(&self) -> bool {
        print!("{self}");
        self.ok()
    }
}

/// A check of the tree as a command and as validate's rows: its command's name, its check, and its self-test (the
/// command's `--self-test`), each a report. Its module holds it as `CHECK` ([`check!`]); the command table runs it
/// (`crate::commands`) and validate's rows name it (`Step::check_of`, `Step::self_test_of`).
pub(crate) struct Check {
    pub(crate) name: &'static str,
    pub(crate) check: fn(&std::path::Path) -> anyhow::Result<Report>,
    pub(crate) self_test: Option<SelfTest>,
}

/// A check's self-test: its row's key and name in validate's table, and what it runs.
pub(crate) struct SelfTest {
    /// `<name>-self-test`.
    pub(crate) key: &'static str,
    /// `<name> --self-test`.
    pub(crate) name: &'static str,
    pub(crate) run: fn() -> Report,
}

impl Check {
    /// The command: `--self-test` its self-test, no argument its check; its report printed, whether it passed.
    ///
    /// # Errors
    /// Any other argument, or the check's own error.
    pub(crate) fn command(&self, root: &std::path::Path, rest: &[String]) -> anyhow::Result<bool> {
        match (rest, &self.self_test) {
            ([], _) => Ok((self.check)(root)?.print()),
            ([a], Some(t)) if a == "--self-test" => Ok((t.run)().print()),
            _ => anyhow::bail!(
                "usage: cargo xtask {}{}",
                self.name,
                if self.self_test.is_some() { " [--self-test]" } else { "" }
            ),
        }
    }
}

/// A [`Check`]: `check!("check-x", check)`, or `check!("check-x", check, self_test)` with its self-test's row key and
/// name spelled from its name.
macro_rules! check {
    ($name:literal, $check:expr) => {
        $crate::util::report::Check {
            name: $name,
            check: $check,
            self_test: None,
        }
    };
    ($name:literal, $check:expr, $self_test:expr) => {
        $crate::util::report::Check {
            name: $name,
            check: $check,
            self_test: Some($crate::util::report::SelfTest {
                key: concat!($name, "-self-test"),
                name: concat!($name, " --self-test"),
                run: $self_test,
            }),
        }
    };
}
pub(crate) use check;
