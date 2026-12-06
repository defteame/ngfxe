// SPDX-License-Identifier: MPL-2.0

//! The goldens' plumbing: reads of committed repository files (census tables, a crate's goldens), the
//! hash-only TSV goldens' rows read and held, and the record sink through which a trial re-records a golden
//! (`NGFXE_TRIAL_RECORD`, a directory outside every git tree). The temporary directories are [`crate::scratch`]'s.
//!
//! A golden is tab-separated text: `#` comments, blank lines, a header line naming the columns, then a row a line.
//! [`rows`] and [`pin`] read and hold the three-column `build\tkey\tvalue` form, [`table`] any other's rows as fields;
//! the two goldens both tracks read have a typed reader each: [`layings`] (the dies laid from a build's inputs) and
//! [`mcu_facts`] (the facts an MCU image's functions derive from each input).

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::corpus::repo_root;
use crate::scratch::inside_git_tree;
use crate::trial::{Checks, Failed};

/// The variable naming the directory re-recorded golden rows are appended to.
pub const RECORD_VAR: &str = "NGFXE_TRIAL_RECORD";

/// Reads a committed file of the repository (`rel` is `/`-separated from the repository root).
///
/// # Errors
/// The I/O error.
pub fn repo_file(rel: &str) -> std::io::Result<Vec<u8>> {
    let p = rel
        .split('/')
        .filter(|c| !c.is_empty())
        .fold(repo_root(), |p, c| p.join(c));
    fs::read(p)
}

/// Whether this run re-records the goldens: `NGFXE_TRIAL_RECORD` names the directory the rows go to ([`record_line`]).
#[must_use]
pub fn recording() -> bool {
    std::env::var_os(RECORD_VAR).is_some_and(|v| !v.is_empty())
}

/// A hash-only TSV golden's rows of `build` whose key starts with `prefix` (`""`: all), by key — the trials' goldens of
/// the DSP's image, the bare harness, the replays, the boot's layout: `build\tkey\tvalue` a line, `#` comments and
/// blank lines skipped (one reader for every trial).
#[must_use]
pub fn rows(golden: &str, build: &str, prefix: &str) -> BTreeMap<String, String> {
    golden
        .lines()
        .filter(|l| is_data(l))
        .filter_map(|l| {
            let mut f = l.splitn(3, '\t');
            let (b, k, v) = (f.next()?, f.next()?, f.next()?);
            (b == build && k.starts_with(prefix)).then(|| (k.to_owned(), v.to_owned()))
        })
        .collect()
}

/// Whether a golden's line holds data: not a `#` comment, not blank.
fn is_data(line: &str) -> bool {
    !line.starts_with('#') && !line.trim().is_empty()
}

/// A golden's rows, each split at its tabs, in its order: `#` comments, blank lines and the header line (the line whose
/// first column is `header`) skipped.
pub fn table<'a>(golden: &'a str, header: &'a str) -> impl Iterator<Item = Vec<&'a str>> {
    golden
        .lines()
        .filter(|l| is_data(l))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(move |f| f.first() != Some(&header))
}

/// A row of a layings golden: `ngfxe-fw-write`'s `tests/golden/laid-dies-ref.tsv`, the dies the reference implementation
/// laid, and the trials' `tests/golden/dct4-dies-added.tsv`, the builds it never laid as ngfxe lays them (in its
/// columns).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayingRow {
    /// The build (`rh20-0408`).
    pub build: String,
    /// The variant: the parts laid (`mcu+ppm+pmm`).
    pub variant: String,
    /// The laying's flags, each input named by its part (`--firmware mcu --ppm ppm`).
    pub args: String,
    /// The inputs laid, `part:<the first 16 hex digits of its SHA-256>` each, comma-separated.
    pub inputs: String,
    /// The laid die's SHA-256 (hex).
    pub laid: String,
}

impl LayingRow {
    /// The 16 hex digits the row pins input `part` by (its `part:` entry of [`LayingRow::inputs`]).
    #[must_use]
    pub fn input(&self, part: &str) -> Option<&str> {
        self.inputs
            .split(',')
            .find_map(|p| p.strip_prefix(part)?.strip_prefix(':'))
    }
}

/// A layings golden's rows, in its order (header `build`).
///
/// # Panics
/// On a row of other than five columns: the golden is broken.
#[must_use]
pub fn layings(golden: &str) -> Vec<LayingRow> {
    table(golden, "build")
        .map(|f| {
            let [build, variant, args, inputs, laid] = f[..] else {
                panic!("a layings row has five columns: {}", f.join("\t"));
            };
            LayingRow {
                build: build.to_owned(),
                variant: variant.to_owned(),
                args: args.to_owned(),
                inputs: inputs.to_owned(),
                laid: laid.to_owned(),
            }
        })
        .collect()
}

/// The row of `build` and `variant` among `rows` (the first, where two are).
#[must_use]
pub fn laying<'a>(rows: &'a [LayingRow], build: &str, variant: &str) -> Option<&'a LayingRow> {
    rows.iter().find(|r| r.build == build && r.variant == variant)
}

/// A row of the MCU image facts' golden (`ngfxe-fw-mcu`'s `tests/golden/mcu-facts-ref.tsv`): what the reference
/// implementation's own functions derived from one input, each fact the first 16 hex digits of its canonical text's
/// SHA-256 (the texts are `ngfxe-fw-mcu`'s corpus trial's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McuFactsRow {
    /// The input: `corpus:<path under NGFXE_CORPUS>` or `dies:<path under the cache's dies>`.
    pub input: String,
    /// Its size in bytes.
    pub size: usize,
    /// The first 16 hex digits of its SHA-256.
    pub sha16: String,
    /// The MCU span, in bytes.
    pub span: u32,
    /// The five facts, in the golden's order: the identity, the entry word and target, header `+0x8C`, the RW record
    /// and the landmarks, each over the span.
    pub groups: [String; 5],
}

/// The MCU image facts' rows, in the golden's order (header `input`).
///
/// # Panics
/// On a row of other than nine columns, or a size or a span that is not a number: the golden is broken.
#[must_use]
pub fn mcu_facts(golden: &str) -> Vec<McuFactsRow> {
    table(golden, "input")
        .map(|f| {
            let [input, size, sha16, span, ident, entry, ppm, rw, sig] = f[..] else {
                panic!("an MCU facts row has nine columns: {}", f.join("\t"));
            };
            McuFactsRow {
                input: input.to_owned(),
                size: size.parse().unwrap_or_else(|_| panic!("{input}: the size {size}")),
                sha16: sha16.to_owned(),
                span: span.parse().unwrap_or_else(|_| panic!("{input}: the span {span}")),
                groups: [ident, entry, ppm, rw, sig].map(str::to_owned),
            }
        })
        .collect()
}

/// Holds `got` (key, value) of `build` to `golden`'s rows, a check each; while [`recording`], appends them to `record`
/// instead. With `all` (a key prefix), the golden's rows of that prefix are exactly these: their count is a check too.
///
/// # Errors
/// The first check that fails; a row that cannot be recorded.
pub fn pin(
    c: &mut Checks,
    golden: &str,
    record: &str,
    build: &str,
    got: &[(String, String)],
    all: Option<&str>,
) -> Result<(), Failed> {
    if recording() {
        for (k, v) in got {
            record_line(record, &format!("{build}\t{k}\t{v}")).map_err(Failed::from)?;
        }
        return c.ok("recorded", true);
    }
    let want = rows(golden, build, all.unwrap_or(""));
    for (k, v) in got {
        c.eq(&format!("golden {k}"), Some(v), want.get(k))?;
    }
    match all {
        Some(prefix) => c.eq(&format!("golden rows {prefix}"), want.len(), got.len()),
        None => Ok(()),
    }
}

/// Appends `line` to `<NGFXE_TRIAL_RECORD>/<name>` when that variable is set (a directory outside every git
/// tree); a no-op otherwise.
///
/// # Errors
/// When the directory is inside a git tree or the write fails.
pub fn record_line(name: &str, line: &str) -> Result<(), String> {
    let Some(dir) = std::env::var_os(RECORD_VAR).filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    let dir = PathBuf::from(dir);
    if inside_git_tree(&dir) {
        return Err(format!("{RECORD_VAR} = {} is inside a git tree", dir.display()));
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
        .map_err(|e| e.to_string())?;
    // one write per line: trials run on parallel threads and processes, and `writeln!` may split the line from
    // its newline across two writes, interleaving another trial's line in between
    let mut buf = String::with_capacity(line.len() + 1);
    buf.push_str(line);
    buf.push('\n');
    f.write_all(buf.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{inside_git_tree, laying, layings, mcu_facts, repo_file, table};

    #[test]
    fn a_table_skips_comments_blank_lines_and_its_header() {
        let text = "# a golden\nid\tvalue\n\na\t1\n  \nb\t2\t\n#\tlast\n";
        let got: Vec<Vec<&str>> = table(text, "id").collect();
        assert_eq!(got, [vec!["a", "1"], vec!["b", "2", ""]]);
    }

    #[test]
    fn a_laying_row_names_its_inputs() {
        let text = "# layings\nbuild\tvariant\targs\tinputs\tlaid_sha256\n\
                    b1\tmcu+pmm\t--firmware mcu --pmm pmm\tmcu:0123456789abcdef,pmm:fedcba9876543210\tff00\n";
        let rows = layings(text);
        let r = laying(&rows, "b1", "mcu+pmm").expect("the row");
        assert_eq!((r.args.as_str(), r.laid.as_str()), ("--firmware mcu --pmm pmm", "ff00"));
        assert_eq!(r.input("pmm"), Some("fedcba9876543210"));
        assert_eq!(r.input("mcu"), Some("0123456789abcdef"));
        assert_eq!(r.input("pm"), None);
        assert!(laying(&rows, "b1", "mcu").is_none());
    }

    #[test]
    fn the_goldens_both_tracks_read_parse_whole() {
        let text = |rel: &str| String::from_utf8(repo_file(rel).expect("the golden")).expect("text");
        let laid = layings(&text(
            "src/firmware-tools/libs/image/ngfxe-fw-write/tests/golden/laid-dies-ref.tsv",
        ));
        assert!(!laid.is_empty());
        let pinned = |r: &super::LayingRow| {
            r.inputs
                .split(',')
                .all(|p| p.split_once(':').is_some_and(|(_, d)| d.len() == 16))
        };
        assert!(laid.iter().all(pinned));
        assert!(!layings(&text("tests/golden/dct4-dies-added.tsv")).is_empty());
        let facts = mcu_facts(&text(
            "src/firmware-tools/libs/image/ngfxe-fw-mcu/tests/golden/mcu-facts-ref.tsv",
        ));
        assert!(!facts.is_empty() && facts.iter().all(|r| r.sha16.len() == 16));
    }

    #[test]
    fn the_repository_reads_and_is_a_git_tree() {
        assert!(inside_git_tree(&super::repo_root()));
        assert!(repo_file("Cargo.toml").unwrap().starts_with(b"# SPDX"));
    }
}
