// SPDX-License-Identifier: MPL-2.0

//! `check-residue`: the code names the C emulator nowhere.
//!
//! Every fact the code took from the C emulator is stated in ngfxe's own words, with its evidence. This check holds
//! every tracked text file to that (sources, configuration, data, goldens, the living documents), the internal
//! documents apart ([`RECORD`]):
//!
//! | Rule | What it finds |
//! |---|---|
//! | `key` | the C emulator's citation keys and its name (`dct4e` in any case, `dct4-emulator`), a document's link into the internal record apart — code reads nothing there |
//! | `oracle` | the C-parity names: `c-oracle`, `c_oracle`, `COracle`, `C_ORACLE` |
//! | `c-ident` | the C-parity identifiers of the tests (`c_test_…`, `c_devtest…`, `c_registry`, `c_quirks…`) |
//! | `vocabulary` | the C emulator as a subject: "C's …", "the C emulator / oracle / tree / factory / cutover …", "C prints / does / writes …", "as C does", "C-parity" |
//! | `bare-key` | a key of its documents without the prefix: "plan 21", "R196 §2", "research 206" |
//! | `file` | one of the C emulator's own source, test or tool file names ([`C_FILES`]); `fbus.c` and `fbus.h` are gnokii's in a file that names gnokii |
//! | `retired` | **the second vocabulary: the names that left** — `repo-policy.toml [retired_names]`: the C emulator's gate scripts by their stems (their `.py` names are the `file` rule's), and ngfxe's own — a crate renamed or deleted, under either spelling (`ngfxe-gui`, `ngfxe_gui`), a folder that moved, a phrase that makes what is gone the reference point ("the egui window's …"); and, with no row of its own, a phrase that waits on a plan's step by its id ("until D9.9": [`UNTIL_STEP`]) — say what is |
//!
//! **Not the C emulator**: the `[C]` evidence tag and its classes, the carry flag ("the C flag"), a lettered stage
//! ("stage C's die"), and TI's C compiler and runtime in the C55x crates ([`TI_C`]), where the `vocabulary` rule does
//! not apply. A line that must use one of these words otherwise carries the marker `not-the-c-emulator`. This file
//! spells the vocabulary out and is not scanned. `--self-test` proves every rule fires on its form and stays quiet on
//! the false friends.
//!
//! **The retired names are counted against a list that only shrinks.** A name, a path or a script's stem is matched
//! whole (`ngfxe-ui` is not found in `ngfxe-ui-core`), a phrase as words in any case (a plural's `s` is still it).
//! Not a hit: a crate README's history row (`| Origin | … |`) and the policy's own table. The mentions are
//! `[retired_names] allow`'s rows (a file, its count, the change that rewrites its lines); a mention beyond a row,
//! fewer than a row says (lower it) or none (drop it) fails, and a name with no row anywhere is refused outright. A
//! name the tree still has (a workspace crate, a path) is not retired and fails. `--list` prints the rows, `--report`
//! every mention. **Does not see**: a retired name nobody added to the table, and a mention in the documents of
//! record, where history is written.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;
use ngfxe_testkit::glob::glob_match;
use regex::Regex;

use crate::util::args::has;
use crate::util::policy::{RetiredAllow, RetiredName, RetiredNames};
use crate::util::ratchet::{Stale, Standing, stale};
use crate::util::{self, report::Report, tree::Source};

use crate::util::report::Check;
use crate::util::report::Print as _;

/// `check-residue`: the command's check and self-test, and validate's rows of it.
pub(crate) const CHECK: Check = crate::util::report::check!("check-residue", check, self_test);

/// The C emulator's own file names (its `src/`, `tests/` and `tools/` at its last tag; the ones the `key` rule
/// already finds left out), matched as words.
#[rustfmt::skip]
const C_FILES: &[&str] = &[
    "accif.c", "accif.h", "align.py", "analyse_tree.py", "analyze.py", "arm7tdmi_bind.c", "arm7tdmi_bind.h",
    "armdis.py", "armfuncs.py", "armscan.py", "armscan2.py", "asicsim.py", "assemble.py", "assert2.py", "assert3.py",
    "asserts.py", "assertscan.py", "asserttab.py", "attrib.py", "attribute.py", "audio.c", "audio.h", "basis.py",
    "battery.c", "battery.h", "blobs.py", "blockmap.py", "blockmap2.py", "board.h", "bootguard.c", "bootguard.h",
    "bootrom.c", "bootrom.h", "boundstab.py", "brain.c", "brain.h", "brom_twins.py", "build.py", "build_corpus.py",
    "build_images.py", "build_labels.py", "build_regmodel.py", "build_tsv.py", "buildcfg.py", "c2guard.c", "c2guard.h",
    "camhwa.c", "camhwa.h", "cbus.c", "cbus.h", "cbusall.py", "cc.c", "check_boot_guard.py", "check_boot_progress.py",
    "check_docs.py", "check_fbus.py", "check_irda.py", "check_keys.py", "check_metric.py", "check_no_firmware.py",
    "check_no_globals.py", "check_no_model_names.py", "check_p2_gate.py", "check_p2_trace.py", "check_reg_dispatch.py",
    "check_repo_size.py", "check_scenarios.py", "check_scratch.py", "check_snapshot.py", "check_spdx.py", "chk1.py",
    "chkesp.py", "cite.py", "classify.py", "cmp.py", "companion.c", "companion.h", "contig.py", "contiguity.py",
    "core.py", "cov.py", "cov2.py", "crop.py", "csn1.c", "csn1.h", "ctsi.c", "ctsi.h", "cxml_count.py", "d.py",
    "d4ann.py", "d4dis.py", "dataref.py", "dct4_assert_extract.py", "dct4_decrypt.py", "dct4crypt_ref.py",
    "decode_adsp.py", "deepscan.py", "detail.py", "devtest_accif.c", "devtest_audio.c", "devtest_battery.c",
    "devtest_camhwa.c", "devtest_cbus.c", "devtest_ctsi.c", "devtest_dsp_l1.c", "devtest_dspmif.c", "devtest_ebusc.c",
    "devtest_fbus.c", "devtest_fbushost.c", "devtest_lcd.c", "devtest_mdi.c", "devtest_mdi_win.c", "devtest_nor.c",
    "devtest_pll.c", "devtest_pmm.c", "devtest_sim.c", "devtest_uem.c", "devtest_uif.c", "devtest_vnet.c", "dieimg.c",
    "dieimg.h", "diff_analyser.py", "difftrace.c", "difftrace.h", "disasm.py", "disfw.c", "dl.py", "dllmatch.py",
    "doc04_delta.py", "doc2txt.py", "doextract.py", "dpc_extract.py", "drift.py", "dsp_l1.c", "dsp_l1.h", "dsp_midi.c",
    "dsp_midi.h", "dsp_speech.c", "dsp_speech.h", "dspmif.c", "dspmif.h", "dualdis.py", "dumptab.py", "dz.py",
    "ebusc.c", "ebusc.h", "emit_tsv.py", "entprof.py", "entry_target.py", "entrypt.c", "entrypt.h", "esim_asserts2.py",
    "ext.py", "extract.py", "extract_all.py", "extract_names.py", "extract_paths.py", "extract_phoenix_dp.py",
    "factory_content.py", "fbus.c", "fbus.h", "fbus_client.py", "fbushost.c", "fbushost.h", "fbusscript.c",
    "fbusscript.h", "fetch_corpus.py", "fetch_singlestep.py", "fetch_threads.py", "fetch_wb.py", "fidfp.py",
    "filerec.py", "final.py", "final2.py", "final_tables.py", "findassert.py", "findblocks.py", "findcalls.py",
    "findconst.py", "finddesc.py", "finddesc2.py", "firmware.h", "fix_isi_dict.py", "flags.py", "flash_table.py",
    "flashovl.c", "flashovl.h", "flatten.py", "fls.py", "fls_parse.py", "fn.py", "fs_read.py", "funcs.py", "fwdump.py",
    "fwident.c", "fwident.h", "g3fetch.py", "gen_appendix.py", "gen_inv.py", "gen_state_fields.py", "gp.py", "gprs.c",
    "gprs.h", "gsm_ie.c", "gsm_ie.h", "hash_tree.py", "hdr.py", "hdrfiles.py", "holdout.py", "hostclock.c",
    "hostclock.h", "hostlink.c", "hostlink.h", "image.c", "image.h", "imports.py", "ini.c", "ini.h", "input.c",
    "input.h", "installshield2008_extract.SUPERSEDED.py", "installshield2012_extract.py", "installshield_extract.py",
    "inv.py", "irda_peer.py", "is_extract2.py", "is_extract_v1.py", "is_extract_v2.py", "isextract.py", "islands.py",
    "join.py", "jpegenc.c", "jpegenc.h", "keymap.c", "keymap.h", "landmark.c", "landmark.h", "landmark_resolve.py",
    "lapdm.c", "lapdm.h", "last.py", "launcher.h", "launcher_stub.c", "launcher_win32.c", "layout.c", "layout.h",
    "layout.py", "lcd.c", "lcd.h", "lcddis.py", "lead3mmi.c", "lead3mmi.h", "lines.py", "litpool_scan.py", "litscan.py",
    "llc.c", "llc.h", "lockstep.py", "lstrace.c", "lstrace.h", "main.c", "manifest.c", "manifest.h", "match.py",
    "mcu_checksum.py", "mdi.h", "mdi_win.c", "mdi_win.h", "merge_tree.py", "minisim.c", "minisim.h", "mirror_nfree.py",
    "misc1.py", "mkflash.py", "mmio_block_count.py", "mmioscan.py", "msc.c", "msi_layout.py", "msi_streams.py",
    "msi_tables.py", "namescan.py", "netport.c", "netport.h", "nor_attach.c", "nor_attach.h", "nor_cfi.c", "nor_cfi.h",
    "osmo.c", "osmo.h", "outputs.c", "outputs.h", "padding.py", "pair.py", "panic.c", "panic.h", "parse_adsp.py",
    "parse_adsp2.py", "paths.c", "paths.h", "paths.py", "pdbchk.py", "pdfctx.py", "pdfgrep.py", "pdftxt.py",
    "pdram_locate.py", "pe.py", "pe_anatomy.py", "pe_info.py", "pe_probe.py", "pedbg.py", "pelib.py", "pestr.py",
    "phones.c", "phones.h", "pinmap.py", "pins.py", "pins2.py", "pll.c", "pll.h", "pm_directory_extract.py",
    "pm_import.py", "pmm.c", "pmm.h", "pmm_read.py", "png.c", "png.h", "polldet.c", "polldet.h", "ppm2.py", "ppmmap.py",
    "prio.py", "probe.c", "probe.h", "probe.py", "probe_is.py", "probe_is2.py", "probe_region.py", "pup.c", "pup.h",
    "px.py", "q.py", "read.py", "read2.py", "read3.py", "read4.py", "regions.py", "registry.c", "relohash.py",
    "relpath.py", "render.py", "resetpath.c", "resetpath.h", "resetscan.py", "resolve.c", "resolve.h", "rewind.c",
    "rewind.h", "rich.py", "rlcmac.c", "rlcmac.h", "rosetta.py", "rosetta2.py", "rows.py", "rtcstate.c", "rtcstate.h",
    "rtti.py", "scan2.py", "scatter_table.py", "scenario.c", "scenario.h", "sect.py", "session.c", "session.h",
    "sgsn.c", "sgsn.h", "sha256.c", "sha256.h", "sig_gen.py", "sigresolve.c", "sigresolve.h", "silicon.c", "silicon.h",
    "simcard.c", "simcard.h", "simif.c", "simif.h", "simrel.py", "sms.c", "sms.h", "snapfile.py", "sound.h",
    "sound_stub.c", "sound_win32.c", "srch.py", "state_fields.inc", "state_rt.h", "stats.py", "strdump.py",
    "strings.py", "strs.py", "stwire.c", "stwire.h", "subsys.py", "symbols.c", "symbols.h", "symdict.py",
    "tab_prodcodes.py", "task_table.py", "tdma.c", "tdma.h", "test_arm_quirks.c", "test_audio.c", "test_be32_lanes.c",
    "test_bootrom.c", "test_brain.c", "test_brain_dma.c", "test_c2_bootguard.c", "test_check_boot_progress.py",
    "test_check_docs.py", "test_check_scenarios.py", "test_cli_aborts.c", "test_cli_defaults.c", "test_cli_flash.c",
    "test_core.c", "test_cpu.c", "test_difftrace.c", "test_disfw.c", "test_dpc_extract.py", "test_factory_content.py",
    "test_fbus_client.py", "test_fbusscript.c", "test_fetch_corpus.py", "test_fls_parse.py", "test_fs_read.py",
    "test_fwident.c", "test_gates.c", "test_gtimer.c", "test_gui_input.c", "test_gui_layout.c", "test_gui_phones.c",
    "test_gui_window.c", "test_hostlink.c", "test_image.c", "test_irda_peer.py", "test_keymap.c", "test_landmark.c",
    "test_litpool_scan.py", "test_lockstep.py", "test_lstrace.c", "test_manifest.c", "test_mcu_checksum.py",
    "test_mkflash.py", "test_nor_attach.c", "test_osmo.c", "test_pm_import.py", "test_probe.c", "test_profile.c",
    "test_resetpath.c", "test_rewind.c", "test_scatter_table.py", "test_scenario.c", "test_session.c",
    "test_sigresolve.c", "test_singlestep.c", "test_smoke.c", "test_space.c", "test_state.c", "test_state_layout.c",
    "test_symbols.c", "test_tool_fixes.py", "test_tripwire.c", "test_two_firmwares.c", "test_two_machines.c",
    "test_upp8m.c", "test_util.h", "timerscan.py", "toml.c", "toml.h", "topic.py", "trace.c", "trace.h", "tracecmp.py",
    "tree_census.py", "tripwire.c", "tripwire.h", "tugroup.py", "uem.c", "uem.h", "uemout.c", "uemout.h", "uif.c",
    "uif.h", "um.h", "unshield.py", "upp8m.c", "upp8m.h", "validate.py", "verify.py", "view.h", "vnet.c", "vnet.h",
    "wav.c", "wav.h", "winctl.c", "winctl.h", "window_stub.c", "window_win32.c", "winui.c", "winui.h", "words.py",
    "x86asserts.py", "xdis.py", "xref.py", "xrefrange.py", "zipcd.py", "zipget.py", "zipwalk.py",
];

/// The names gnokii's sources share with it: gnokii's in a file that names gnokii.
const GNOKII_FILES: &[&str] = &["fbus.c", "fbus.h"];

/// Whether a path is a document — the only place a link into the record's folder may stand.
fn document(path: &str) -> bool {
    path.ends_with(".md")
}

/// The files where the C emulator is named: the list of its Python tools' defects, the changelog, this file and the
/// citations' check.
const RECORD: &[&str] = &[
    "tests/golden/python-defects.md",
    "CHANGELOG.md",
    "tools/xtask/src/checks/residue.rs",
    // the citations' check names the record's keys among those it refuses
    "tools/xtask/src/checks/citations.rs",
];

/// The subjects that make "the C …" the C emulator.
const NOUNS: &str = "emulator|oracle|tree|checkout|factory|cutover|project|harness|frontend|launcher|registry|\
                     resolver|scheduler|runner|checker|checkers|parity|twin|era|leg|original|implementation|binary|\
                     binaries|build|builds|test|tests|devtest|devtests|side|gate|port|world|window";

/// What "C …" does when it is the C emulator.
const VERBS: &str = "does|did|doesn't|didn't|writes|wrote|keeps|kept|reads|prints|printed|computes|computed|refuses|\
                     refused|counts|counted|declares|declared|names|named|stores|stored|takes|took|accepts|accepted|\
                     emits|emitted|lays|laid|holds|held|treats|treated|answers|answered|ignores|ignored|drops|dropped|\
                     clamps|returns|returned|calls|called|runs|ran|draws|drew|parses|parsed|checks|checked|models|\
                     modelled|would|never|always";

/// The words before a letter that make it a label ("stage C's die", "phase C runs"), not the language.
const LABELS: &[&str] = &[
    "stage", "phase", "step", "part", "class", "tier", "case", "column", "option", "variant", "group", "type", "form",
    "wave", "lane", "facet", "lens", "appendix", "app.", "annex",
];

/// One rule.
struct Rule {
    /// The rule's name in the report.
    name: &'static str,
    re: Regex,
    /// A match right after one of these characters is not one (the regex crate has no look-behind); `w` stands for
    /// any alphanumeric character.
    not_after: &'static str,
    /// The C55x crates' TI C is not the C emulator.
    ti_exempt: bool,
}

fn rule(name: &'static str, re: &str, not_after: &'static str, ti_exempt: bool) -> Rule {
    Rule {
        name,
        re: Regex::new(re).expect("a rule's pattern compiles"),
        not_after,
        ti_exempt,
    }
}

fn rules() -> Vec<Rule> {
    let files = C_FILES.iter().map(|f| regex::escape(f)).collect::<Vec<_>>().join("|");
    vec![
        rule("key", r"(?i)dct4e|dct4-emulator", "", false),
        rule("oracle", r"c-oracle|c_oracle|COracle|C_ORACLE|C-oracle", "", false),
        rule(
            "c-ident",
            r"\bc_(?:test|devtest|registry|quirks|four_boards|verdicts)\w*",
            "",
            false,
        ),
        rule("vocabulary", r"\bC['’]s\b", "w_.:-'’[", true),
        rule("vocabulary", &format!(r"\b[Tt]he C (?:{NOUNS})\b"), "", true),
        rule("vocabulary", &format!(r"\bC (?:{NOUNS})\b"), "w_.:/-'’[", true),
        rule("vocabulary", &format!(r"\bC (?:{VERBS})\b"), "w_.:/-'’[", true),
        rule("vocabulary", r"\b(?:as|than|like|against) C\b", "", true),
        rule("vocabulary", r"\bC-(?:parity|side|ported|exact)\b", "", true),
        rule(
            "bare-key",
            r"\b[Pp]lan 21\b|\bdocs?/\d{2}\b|\bR[12]\d{2} (?:§|s\d)|\b[Rr]esearch \d{1,3}\b",
            "w_./-",
            false,
        ),
        rule("file", &format!(r"\b(?:{files})\b"), "w_./-", false),
    ]
}

/// The paths where the C vocabulary is TI's C (globs).
const TI_C: [&str; 4] = [
    "src/emulator/libs/translator/**",
    "tools/c55x/ngfxe-c55x-ref/**",
    "src/shared/libs/isa/*c55x*/**",
    "src/emulator/libs/cpu/*c55x*/**",
];

/// Whether the C vocabulary of `path` is TI's C.
fn ti_c(path: &str) -> bool {
    TI_C.iter().any(|g| glob_match(g, path))
}

/// The paths this check is scoped by, for `check-scopes` (a renamed folder must not empty an exemption unnoticed):
/// each as (a glob or a file, whether it is a glob).
pub(crate) fn scopes() -> Vec<(String, bool)> {
    let mut v: Vec<(String, bool)> = RECORD
        .iter()
        .map(|r| {
            if r.ends_with('/') {
                (format!("{r}**"), true)
            } else {
                ((*r).to_owned(), false)
            }
        })
        .collect();
    v.extend(TI_C.iter().map(|g| ((*g).to_owned(), true)));
    v
}

/// The files the check reads: every tracked file but the documents of record (a binary file is passed over when
/// read). `check-docs` takes the same line for its `path` and `name` rules: a document of record cites what was.
pub(crate) fn scanned(path: &str) -> bool {
    !RECORD
        .iter()
        .any(|r| path == *r || (r.ends_with('/') && path.starts_with(r)))
}

/// Whether the character before a match disqualifies it.
fn after(c: char, not_after: &str) -> bool {
    (not_after.contains('w') && c.is_alphanumeric()) || (c != 'w' && not_after.contains(c))
}

/// Whether the text before a `vocabulary` match makes its letter a label (see [`LABELS`]).
fn labelled(before: &str) -> bool {
    let word = before
        .trim_end()
        .rsplit(|c: char| c.is_whitespace() || c == '(')
        .next()
        .unwrap_or("");
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    LABELS.iter().any(|l| word.eq_ignore_ascii_case(l))
}

/// Every hit in one file's text: (line, rule, the match).
fn scan(path: &str, text: &str, rules: &[Rule]) -> Vec<(usize, &'static str, String)> {
    let mut out = Vec::new();
    let ti = ti_c(path);
    let gnokii = text.contains("gnokii");
    let linked = document(path);
    for (no, line) in text.lines().enumerate() {
        if line.contains("not-the-c-emulator") {
            continue;
        }
        for r in rules {
            if r.ti_exempt && ti {
                continue;
            }
            for m in r.re.find_iter(line) {
                let (before, rest) = (&line[..m.start()], &line[m.end()..]);
                if before.chars().next_back().is_some_and(|c| after(c, r.not_after)) {
                    continue;
                }
                let quiet = match r.name {
                    // the record's own folder, linked by a document; code reads nothing there
                    "key" => linked && before.ends_with("record/"),
                    // a lettered stage; a formula's C(…)
                    "vocabulary" => labelled(before) || rest.starts_with('('),
                    "file" => gnokii && GNOKII_FILES.contains(&m.as_str()),
                    _ => false,
                };
                if !quiet {
                    out.push((no + 1, r.name, m.as_str().to_owned()));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The second vocabulary: the names that left.

/// The marker of a crate README's history row (`| Origin | … |`): where a crate says what it came from, a retired name
/// is cited as history and is no hit.
const ORIGIN_ROW: &str = "| Origin |";

/// The policy's own table of the names: its lines spell them and are not scanned.
const POLICY: &str = "repo-policy.toml";
const POLICY_TABLE: &str = "retired_names";

/// The table a TOML line opens (`[name]`, `[[name]]`, a comment after it or not): its name. A line of an array that
/// begins with a bracket (`["a", "b"],`) opens none.
fn table_header(line: &str) -> Option<&str> {
    let t = line.split('#').next().unwrap_or_default().trim();
    let name = t
        .strip_prefix("[[")
        .and_then(|r| r.strip_suffix("]]"))
        .or_else(|| t.strip_prefix('[').and_then(|r| r.strip_suffix(']')))?;
    let name = name.trim();
    (!name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')))
    .then_some(name)
}

/// A phrase that waits on a plan's step by its id (`until D9.9`: a capital, a digit, a dot and a number): refused
/// wherever it stands, its text in the finding, though no row of the table names it, and counted against no row --
/// say what is. Two capitals are a part's status bit as often (`until SR.7 is set`), so the rule takes one capital and
/// one digit alone. A version after `until` is written in lower case (`until v2.1`): in capitals (`until V2.1`) it
/// reads as a step.
const UNTIL_STEP: &str = r"\b[Uu]ntil [A-Z]\d\.\d+[a-z]?\b";

/// The retired names as the scan matches them: every spelling in one pattern, read over a whole text at once.
struct Retired {
    /// Every name's spellings, the longest first (so a longer name is never read as a shorter one's start), then the
    /// phrases, without regard to case.
    re: Regex,
    /// A name's spelling → the name: itself, and a crate name's library form (`ngfxe-gui`, `ngfxe_gui`).
    names: BTreeMap<String, String>,
    /// A phrase in lower case → the phrase as the table writes it. Words (a space in the name) are matched as words,
    /// whatever the case ([`phrase_on`]); a name or a path is matched whole.
    phrases: BTreeMap<String, String>,
    /// [`UNTIL_STEP`], to tell its hits from the names'.
    step: Regex,
}

/// The names compiled: a name with a hyphen also in its underscore spelling; a phrase without regard to case.
fn retired(table: &[RetiredName]) -> Retired {
    let (mut names, mut phrases) = (BTreeMap::new(), BTreeMap::new());
    for n in table {
        if n.name.contains(' ') {
            phrases.insert(n.name.to_lowercase(), n.name.clone());
            continue;
        }
        names.insert(n.name.clone(), n.name.clone());
        if !n.name.contains('/') && n.name.contains('-') {
            names.insert(n.name.replace('-', "_"), n.name.clone());
        }
    }
    let mut spellings: Vec<&String> = names.keys().collect();
    spellings.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    let mut alts: Vec<String> = spellings.into_iter().map(|s| regex::escape(s)).collect();
    if !phrases.is_empty() {
        let p: Vec<String> = phrases.keys().map(|s| regex::escape(s)).collect();
        alts.push(format!("(?i:{})", p.join("|")));
    }
    // the step's phrase, whatever the table holds
    alts.push(UNTIL_STEP.to_owned());
    Retired {
        re: Regex::new(&alts.join("|")).expect("escaped names compile"),
        names,
        phrases,
        step: Regex::new(UNTIL_STEP).expect("the step's phrase compiles"),
    }
}

/// Whether a character continues a name (`ngfxe-ui` is not found in `ngfxe-ui-core`, nor `ngfxe-catalog` in
/// `ngfxe-catalogue`).
fn names_on(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// Whether a phrase found at `start..end` stands as words: no letter or digit just before it, none just after it
/// save a plural's `s` (`ngfxe serve` is in `ngfxe serve's` and `ngfxe serves`, not in `ngfxe server`).
fn phrase_on(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let mut after = text[end..].chars();
    let next = match after.next() {
        Some('s' | 'S') => after.next(),
        next => next,
    };
    !before.is_some_and(char::is_alphanumeric) && !next.is_some_and(char::is_alphanumeric)
}

/// Every retired name in one file's text: (line, the name; a phrase that waits on a plan's step, its own text). Not a
/// hit: a crate README's origin row, and the policy's own table.
fn retired_hits(path: &str, text: &str, names: &Retired) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut found = names.re.find_iter(text).peekable();
    if found.peek().is_none() {
        return out;
    }
    let readme = path.rsplit('/').next() == Some("README.md");
    // each line's start, and — in the policy — whether it is a line of the names' own table
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut own_table = Vec::new();
    if path == POLICY {
        let mut inside = false;
        for line in text.split('\n') {
            if let Some(table) = table_header(line) {
                inside = table == POLICY_TABLE;
            }
            own_table.push(inside);
        }
    }
    for m in found {
        let no = starts.partition_point(|s| *s <= m.start());
        if own_table.get(no - 1).copied().unwrap_or(false) {
            continue;
        }
        let line = &text[starts[no - 1]..starts.get(no).map_or(text.len(), |s| s - 1)];
        if readme && line.trim_start().starts_with(ORIGIN_ROW) {
            continue;
        }
        let name = match names.names.get(m.as_str()) {
            Some(name) => {
                // a retired path is one from the root: `assets/skins` is not found in `modules/ngfxe-assets/skins`
                let before = text[..m.start()].chars().next_back();
                let whole = !before.is_some_and(names_on)
                    && !(name.contains('/') && before == Some('/'))
                    && !text[m.end()..].chars().next().is_some_and(names_on);
                whole.then(|| name.clone())
            }
            None if names.step.is_match(m.as_str()) => Some(m.as_str().to_owned()),
            None => names
                .phrases
                .get(&m.as_str().to_lowercase())
                .filter(|_| phrase_on(text, m.start(), m.end()))
                .cloned(),
        };
        out.extend(name.map(|n| (no, n)));
    }
    out
}
/// What the second vocabulary found, against `[retired_names] allow`.
#[derive(Default)]
pub(crate) struct RetiredOutcome {
    /// What fails: a name beyond the list, a row behind it, a mistake in the table, a phrase that waits on a step.
    failures: Vec<String>,
    /// Every hit of a retired name by file, the rows' to count: (line, name).
    by_file: BTreeMap<String, Vec<(usize, String)>>,
}

/// The hits by file against the allow rows, by the one judge of a shrinking list ([`Standing`]): a hit in a file with
/// no row, more than a row says, fewer (lower it), a row with none (drop it) — each fails, so the list is exact and
/// only shrinks. A phrase that waits on a plan's step ([`UNTIL_STEP`]) fails with its text wherever it stands, and
/// counts against no row. `scanned`: the files read. `since`: a name's own words for the finding.
fn judge_retired(
    table: &RetiredNames,
    by_file: BTreeMap<String, Vec<(usize, String)>>,
    scanned: &BTreeSet<String>,
) -> RetiredOutcome {
    let mut failures = Vec::new();
    let step = Regex::new(&format!("^(?:{UNTIL_STEP})$")).expect("the step's phrase compiles");
    // the step's phrases apart: each a finding of its own, the rest the names a row counts
    let mut of_names = BTreeMap::new();
    for (path, hits) in by_file {
        let (steps, names): (Vec<_>, Vec<_>) = hits.into_iter().partition(|(_, hit)| step.is_match(hit));
        for (line, phrase) in steps {
            failures.push(format!(
                "{path}:{line}: `{phrase}` waits on a plan's step by its id, which names nothing a reader has -- say \
                 what is"
            ));
        }
        if !names.is_empty() {
            of_names.insert(path, names);
        }
    }
    let by_file = of_names;
    let since = |name: &str| {
        table
            .names
            .iter()
            .find(|n| n.name == name)
            .map_or("", |n| n.since.as_str())
    };
    let lines = |h: &[(usize, String)]| {
        let mut l: Vec<usize> = h.iter().map(|x| x.0).collect();
        l.dedup();
        l.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
    };
    for (path, found) in &by_file {
        let listed = table.allow.iter().find(|a| &a.path == path).map(|a| a.hits);
        match Standing::of(found.len(), listed) {
            Standing::Unlisted => {
                for (line, name) in found {
                    failures.push(format!(
                        "{path}:{line}: retired: `{name}` left the tree ({}) -- say what is there now; its history is \
                         the documents of record's and a crate README's Origin row's",
                        since(name)
                    ));
                }
            }
            Standing::Grown(listed) => failures.push(format!(
                "{path}: {} retired names, {listed} listed -- a new one (they are at lines {})",
                found.len(),
                lines(found)
            )),
            Standing::Shrunk(listed) => failures.push(format!(
                "{path}: {} retired names, {listed} listed -- lower the row's count in repo-policy.toml \
                 [retired_names] (the list only shrinks)",
                found.len()
            )),
            Standing::Held => {}
        }
    }
    let mut seen = BTreeSet::new();
    for a in &table.allow {
        let at = format!("[retired_names] allow `{}`", a.path);
        if !seen.insert(&a.path) {
            failures.push(format!("{at}: listed twice"));
        }
        if let Some(Stale::Gone(s) | Stale::Spent(s)) = stale(
            &at,
            &a.path,
            a.hits,
            scanned,
            &by_file,
            ("no file the check reads", "retired names"),
        ) {
            failures.push(s);
        }
    }
    let mut named = BTreeSet::new();
    for n in &table.names {
        let at = format!("[retired_names] `{}`", n.name);
        if !named.insert(&n.name) {
            failures.push(format!("{at}: listed twice"));
        }
    }
    RetiredOutcome { failures, by_file }
}

/// A name of the table that the tree still has is not retired: a workspace crate of that name, or a folder or file at
/// that path.
fn not_retired(table: &RetiredNames, crates: &BTreeSet<String>, paths: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for n in &table.names {
        let name = n.name.as_str();
        if crates.contains(name) {
            out.push(format!(
                "[retired_names] `{name}`: a workspace crate carries the name (it is not retired: drop the row)"
            ));
        } else if name.contains('/')
            && paths
                .iter()
                .any(|p| p == name || p.strip_prefix(name).is_some_and(|r| r.starts_with('/')))
        {
            out.push(format!(
                "[retired_names] `{name}`: the tree has the path (it is not retired: drop the row)"
            ));
        }
    }
    out
}

/// `cargo xtask check-residue [--list] [--report] | --self-test`: `--list` prints the rows of `[retired_names] allow`,
/// `--report` every listed hit with its line.
pub(crate) fn command(root: &Path, rest: &[String]) -> Result<bool> {
    if has(rest, "--self-test") {
        return Ok(self_test().print());
    }
    let (r, retired) = check_both(root)?;
    if has(rest, "--list") {
        util::ratchet::print_rows(&retired.by_file);
    }
    if has(rest, "--report") {
        for (path, hits) in &retired.by_file {
            for (line, name) in hits {
                println!("check-residue: report: {path}:{line}: retired: `{name}`");
            }
        }
    }
    Ok(r.print())
}

/// The check over the working tree.
///
/// # Errors
/// The file listing's, the policy's, the workspace's.
pub(crate) fn check(root: &Path) -> Result<Report> {
    Ok(check_both(root)?.0)
}

/// [`check`] with what the second vocabulary found, for the command's lists.
fn check_both(root: &Path) -> Result<(Report, RetiredOutcome)> {
    let mut r = Report::new("check-residue");
    let rules = rules();
    let pol = util::policy::load(root)?;
    let names = retired(&pol.retired_names.names);
    let paths = util::tree::paths(root, Source::Worktree)?;
    let mut files = 0;
    let mut by_file = BTreeMap::new();
    let mut read = BTreeSet::new();
    for p in &paths {
        if !scanned(p) {
            continue;
        }
        let Ok(bytes) = std::fs::read(root.join(p)) else {
            continue;
        };
        if util::tree::binary(&bytes) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        files += 1;
        read.insert(p.clone());
        for (line, rule, m) in scan(p, &text, &rules) {
            r.fail(format!(
                "{p}:{line}: {rule}: `{m}` names the C emulator: say it in ngfxe's own words"
            ));
        }
        let found = retired_hits(p, &text, &names);
        if !found.is_empty() {
            by_file.insert(p.clone(), found);
        }
    }
    let crates: BTreeSet<String> = util::workspace::load(root)?
        .members
        .iter()
        .map(|m| m.name.clone())
        .collect();
    for f in not_retired(&pol.retired_names, &crates, &paths) {
        r.fail(f);
    }
    let retired = judge_retired(&pol.retired_names, by_file, &read);
    for f in &retired.failures {
        r.fail(f.clone());
    }
    r.note(format!(
        "{files} files read; {} retired names known, {} mentions left in {} files, each a row of [retired_names] allow",
        pol.retired_names.names.len(),
        retired.by_file.values().map(Vec::len).sum::<usize>(),
        retired.by_file.len()
    ));
    Ok((r, retired))
}

/// Every rule on its form, and the false friends; then the second vocabulary's ([`retired_self_test`]).
pub(crate) fn self_test() -> Report {
    let mut r = Report::new("check-residue --self-test");
    let rules = rules();
    let fires: &[(&str, &str, &str)] = &[
        ("crates/x/src/a.rs", "// see dct4e:R186 §2", "key"), // not-a-citation: the rule's fixture
        ("crates/x/src/a.rs", "// the DCT4E_CACHE alias", "key"),
        ("crates/x/src/a.rs", "../dct4-emulator-corpus", "key"),
        ("docs/architecture/hle.md", "as `dct4e:R186 §2` says", "key"), // not-a-citation: the rule's fixture
        ("crates/x/src/a.rs", "Registry::c_oracle()", "oracle"),
        ("crates/x/tests/a.rs", "fn c_test_tdma() {}", "c-ident"),
        ("crates/x/src/a.rs", "// in C's order", "vocabulary"),
        ("crates/x/src/a.rs", "// the C factory's cache", "vocabulary"),
        ("crates/x/src/a.rs", "// as C does", "vocabulary"),
        ("crates/x/src/a.rs", "// C prints the empty hex", "vocabulary"),
        ("crates/x/src/a.rs", "// a C-parity test", "vocabulary"),
        ("crates/x/src/a.rs", "// Plan 21 P3: the reset state", "bare-key"),
        ("crates/x/src/a.rs", "// the docs/23 condition", "bare-key"), // not-a-citation: the bare-key rule's fixture
        ("tools/xtask/docker/a.sh", "# unanswered (R196 s3.2)", "bare-key"),
        ("crates/x/src/a.rs", "// ported from upp8m.c:455", "file"),
        ("crates/x/src/a.rs", "// see fbus.c:566", "file"),
        ("src/emulator/libs/cpu/ngfxe-cpu-c55x/src/a.rs", "// dct4e:R184", "key"), // not-a-citation: a fixture
        (
            "crates/x/tests/oracle/a.c",
            " *   cl /DDCT4E_GUEST_ENDIAN_LITTLE=1",
            "key",
        ),
        (
            "crates/x/tests/a.rs",
            "let p = root.join(\"docs/record/dct4e/generated\");", // not-a-citation: the rule's fixture
            "key",
        ),
        ("crates/x/tests/fixtures/a.tsv", "0x0100\t16\taudio.c\tSELF", "file"),
    ];
    for (path, line, rule) in fires {
        let got = if scanned(path) {
            scan(path, line, &rules)
        } else {
            Vec::new()
        };
        if !got.iter().any(|(_, n, _)| n == rule) {
            r.fail(format!("`{line}` ({path}) is not caught by `{rule}`: {got:?}"));
        }
    }
    let quiet: &[(&str, &str)] = &[
        ("crates/x/src/a.rs", "// [C] measured; [C:fw] the firmware's table"),
        ("crates/x/src/a.rs", "// the C flag after ADDS"),
        ("crates/x/src/a.rs", "// Nokia's hw_cbus.c line 120"),
        ("crates/x/src/a.rs", "// gnokii's fbus.c:566 and Gammu's fbus2.c"),
        (
            "crates/x/src/a.rs",
            "// the decision c-parity-ends-x", // a false friend's fixture
        ),
        (
            "crates/x/src/a.rs",
            "// Stage C's budget; when stage C sends the factory set; phase C runs",
        ),
        (
            "tests/tests/a.rs",
            "c.ok(\"stage C answered\", stamp.stage_c.answered)?;",
        ),
        (
            "crates/x/src/a.rs",
            "// read as C(4) the list has 117 entries, printed as C(C(4)",
        ),
        (
            "docs/guide/README.md",
            "kept in the record ([`USAGE-gui.md`](../record/dct4e/USAGE-gui.md))",
        ),
        (
            "src/emulator/libs/cpu/ngfxe-cpu-c55x/src/a.rs",
            "// the C runtime's multiply; the ISRs' C code",
        ),
        ("crates/x/src/a.rs", "// as C's sibling, not-the-c-emulator"),
        ("tests/golden/python-defects.md", "dct4e:R186"), // not-a-citation: a path the check leaves alone
        ("CHANGELOG.md", "the C oracle retired"),
        ("CHANGELOG.md", "dct4-emulator's docs at c-oracle-1"),
    ];
    for (path, line) in quiet {
        let got = if scanned(path) {
            scan(path, line, &rules)
        } else {
            Vec::new()
        };
        if !got.is_empty() {
            r.fail(format!("`{line}` ({path}) should pass: {got:?}"));
        }
    }
    retired_self_test(&mut r);
    r.note(format!(
        "{} forms caught, {} false friends quiet",
        fires.len(),
        quiet.len()
    ));
    r
}

/// The second vocabulary's negative controls: a retired crate under either spelling, a path, a script's stem and a
/// phrase are each found, and their longer namesakes are not; a README's origin row and the policy's own table are
/// no hits; and the list is exact — a hit in an unlisted file, more or fewer than a row says, a row with none, a row
/// for a file that is not read, a row twice or without its `until`, a name the tree still has, each fail.
fn retired_self_test(r: &mut Report) {
    let name = |name: &str| RetiredName {
        name: name.to_owned(),
        since: String::from("ZZ.0: its successor"),
    };
    let table = |allow: &[(&str, usize, &str)]| RetiredNames {
        names: [
            "ngfxe-old-kit",
            "ngfxe-ui",
            "crates/gone",
            "check_old_gate",
            "old window's",
            "old gate run",
        ]
        .map(name)
        .into(),
        allow: allow
            .iter()
            .map(|(path, hits, until)| RetiredAllow {
                path: (*path).to_owned(),
                hits: *hits,
                until: (*until).to_owned(),
            })
            .collect(),
    };
    let names = retired(&table(&[]).names);
    let policy = "[layers]\n# ngfxe-ui until it goes\n[retired_names] # the names\nnames = [{ name = \"ngfxe-ui\" }]\n\
                  allow = [\n  [\"crates/gone/a.rs\", \"ngfxe-ui\"],\n]\n[[wasm]]\n# ngfxe-ui again\n";
    let hits: &[(&str, &str, &[&str])] = &[
        ("crates/x/src/a.rs", "// as ngfxe-old-kit did", &["ngfxe-old-kit"]),
        ("crates/x/src/a.rs", "use ngfxe_old_kit::Theme;", &["ngfxe-old-kit"]),
        (
            "crates/x/src/a.rs",
            "// ngfxe-old-kit-two and ngfxe_old_kit2 are other crates; ngfxe-ui-core too",
            &[],
        ),
        (
            "crates/x/src/a.rs",
            "// see crates/gone/src, and the docs of crates/gone.",
            &["crates/gone", "crates/gone"],
        ),
        (
            "crates/x/src/a.rs",
            "// crates/gone-by and my-crates/gonef are not it",
            &[],
        ),
        // a retired path is one from the root: deeper in another path it is not it
        ("crates/x/src/a.rs", "// see data/crates/gone/src", &[]),
        (
            "tools/xtask/src/v.rs",
            "// App. C: check_old_gate, check_old_gates, check_old_gate_two",
            &["check_old_gate"],
        ),
        ("web/src/a.ts", "// like the Old Window's menu", &["old window's"]),
        // a phrase as words: its plural is it, a longer word is not
        (
            "docs/x.md",
            "the old gate run, two Old Gate Runs.",
            &["old gate run", "old gate run"],
        ),
        ("docs/x.md", "an old gate runner, a bold gate run, old gate runs2", &[]),
        (
            "crates/x/README.md",
            "| Origin | `ngfxe-old-kit` (WP 1), split by ZZ.0 |",
            &[],
        ),
        ("crates/x/README.md", "It was `ngfxe-old-kit` once.", &["ngfxe-old-kit"]),
        // a phrase that waits on a plan's step by its id, with no row of its own, counted under its text: a version in
        // capitals reads as one (a version after `until` is written in lower case); a part's status bit, a version in
        // lower case and a step with no number are none
        (
            "crates/x/src/a.rs",
            "// kept until D9.9; Until X9.9b, then; supported until V2.1",
            &["until D9.9", "Until X9.9b", "until V2.1"],
        ),
        (
            "crates/x/src/a.rs",
            "// until SR.7 is set; until v2.1; until D9 lands; untilD9.9",
            &[],
        ),
        (
            "docs/architecture/x.md",
            "| Origin | `ngfxe-old-kit` |",
            &["ngfxe-old-kit"],
        ),
        ("repo-policy.toml", policy, &["ngfxe-ui", "ngfxe-ui"]),
    ];
    for (path, text, want) in hits {
        let got: Vec<String> = retired_hits(path, text, &names).into_iter().map(|(_, n)| n).collect();
        if got != *want {
            r.fail(format!(
                "retired names in `{text}` ({path}): expected {want:?}, got {got:?}"
            ));
        }
    }
    let lines: Vec<usize> = retired_hits("repo-policy.toml", policy, &names)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    if lines != [2, 9] {
        r.fail(format!(
            "the policy's own table is not scanned: hits at lines {lines:?}"
        ));
    }
    for (line, want) in [
        ("[retired_names] # the names", Some("retired_names")),
        ("  [[size.zones]]", Some("size.zones")),
        ("  [\"a\", \"b\"],", None),
        ("allow = [", None),
        ("[]", None),
    ] {
        if table_header(line) != want {
            r.fail(format!(
                "the table `{line}` opens: {:?}, expected {want:?}",
                table_header(line)
            ));
        }
    }
    let found = |files: &[(&str, usize)]| -> BTreeMap<String, Vec<(usize, String)>> {
        files
            .iter()
            .map(|(p, n)| {
                let hits = (1..=*n).map(|l| (l, String::from("ngfxe-old-kit"))).collect();
                ((*p).to_owned(), hits)
            })
            .collect()
    };
    let read: BTreeSet<String> = ["crates/x/src/a.rs", "crates/x/src/b.rs", "docs/x.md"]
        .map(str::to_owned)
        .into();
    type Case<'a> = (
        &'a str,
        Vec<(&'a str, usize, &'a str)>,
        Vec<(&'a str, usize)>,
        Vec<&'a str>,
    );
    let cases: Vec<Case<'_>> = vec![
        (
            "as listed",
            vec![("crates/x/src/a.rs", 2, "ZZ.0")],
            vec![("crates/x/src/a.rs", 2)],
            vec![],
        ),
        (
            "a file with no row",
            vec![],
            vec![("crates/x/src/a.rs", 2)],
            vec![
                "crates/x/src/a.rs:1: retired: `ngfxe-old-kit` left the tree (ZZ.0: its successor)",
                "crates/x/src/a.rs:2: retired: `ngfxe-old-kit` left the tree",
            ],
        ),
        (
            "more than its row says",
            vec![("crates/x/src/a.rs", 2, "ZZ.0")],
            vec![("crates/x/src/a.rs", 3)],
            vec!["crates/x/src/a.rs: 3 retired names, 2 listed -- a new one (they are at lines 1, 2, 3)"],
        ),
        (
            "fewer than its row says",
            vec![("crates/x/src/a.rs", 2, "ZZ.0")],
            vec![("crates/x/src/a.rs", 1)],
            vec!["crates/x/src/a.rs: 1 retired names, 2 listed -- lower the row's count"],
        ),
        (
            "a row with none",
            vec![("crates/x/src/a.rs", 2, "ZZ.0"), ("crates/x/src/b.rs", 1, "ZZ.0")],
            vec![("crates/x/src/a.rs", 2)],
            vec!["[retired_names] allow `crates/x/src/b.rs`: listed with 1 retired names, has none -- drop the row"],
        ),
        (
            "a row for a file that is not read",
            vec![("crates/x/src/gone.rs", 1, "ZZ.0")],
            vec![],
            vec!["[retired_names] allow `crates/x/src/gone.rs`: no file the check reads"],
        ),
        (
            "a row twice (an empty `until` is the policy's to refuse, when it is read)",
            vec![("docs/x.md", 1, "ZZ.0"), ("docs/x.md", 1, "ZZ.0")],
            vec![("docs/x.md", 1)],
            vec![
                "[retired_names] allow `docs/x.md`: listed twice", // not-a-citation: the check's own fixture
            ],
        ),
    ];
    for (what, allow, files, want) in cases {
        let got = judge_retired(&table(&allow), found(&files), &read).failures;
        let missed = want.iter().any(|w| !got.iter().any(|g| g.contains(w)));
        if missed || got.len() != want.len() {
            r.fail(format!(
                "the retired names' list, {what}: expected {want:?}, got {got:?}"
            ));
        }
    }
    // a phrase that waits on a plan's step fails with its text wherever it stands, and counts against no row: in a
    // file with no row, in a file whose row it would have kept (a name gone, the phrase come), beside a row with no
    // name left
    let with_step = |path: &str, names: usize, line: usize| -> BTreeMap<String, Vec<(usize, String)>> {
        let mut hits: Vec<(usize, String)> = (1..=names).map(|l| (l, String::from("ngfxe-old-kit"))).collect();
        hits.push((line, String::from("until D9.9")));
        BTreeMap::from([(path.to_owned(), hits)])
    };
    let said = |path: &str, line: usize| {
        format!("{path}:{line}: `until D9.9` waits on a plan's step by its id, which names nothing a reader has")
    };
    let steps = [
        (
            "a file with no row",
            vec![],
            with_step("crates/x/src/b.rs", 1, 4),
            [
                said("crates/x/src/b.rs", 4),
                "crates/x/src/b.rs:1: retired: `ngfxe-old-kit` left the tree".to_owned(),
            ],
        ),
        (
            "a row it would have kept",
            vec![("crates/x/src/a.rs", 2, "ZZ.0")],
            with_step("crates/x/src/a.rs", 1, 3),
            [
                said("crates/x/src/a.rs", 3),
                "crates/x/src/a.rs: 1 retired names, 2 listed -- lower the row's count".to_owned(),
            ],
        ),
        (
            "a row with no name left",
            vec![("crates/x/src/a.rs", 1, "ZZ.0")],
            with_step("crates/x/src/a.rs", 0, 2),
            [
                said("crates/x/src/a.rs", 2),
                "[retired_names] allow `crates/x/src/a.rs`: listed with 1 retired names, has none -- drop the row"
                    .to_owned(),
            ],
        ),
    ];
    for (what, allow, files, want) in steps {
        let got = judge_retired(&table(&allow), files, &read).failures;
        let missed = want.iter().any(|w| !got.iter().any(|g| g.contains(w.as_str())));
        if missed || got.len() != want.len() || got.iter().any(|g| g.contains("until a plan's step")) {
            r.fail(format!(
                "a plan's step's phrase, {what}: expected {want:?}, got {got:?}"
            ));
        }
    }
    let crates: BTreeSet<String> = ["ngfxe-ui", "ngfxe-x-one"].map(str::to_owned).into();
    let paths = ["crates/gone/src/lib.rs", "crates/x/src/a.rs"].map(str::to_owned);
    let got = not_retired(&table(&[]), &crates, &paths);
    let want = [
        "[retired_names] `ngfxe-ui`: a workspace crate carries the name",
        "[retired_names] `crates/gone`: the tree has the path",
    ];
    if got.len() != want.len() || want.iter().any(|w| !got.iter().any(|g| g.contains(w))) {
        r.fail(format!("names the tree still has: expected {want:?}, got {got:?}"));
    }
}
