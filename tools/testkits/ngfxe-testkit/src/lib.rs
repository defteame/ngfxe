// SPDX-License-Identifier: MPL-2.0

//! Test support: corpus roots, loud-skip trials, synthetic builders, golden plumbing.
//!
//! It depends on the base crates, `ngfxe-fw-core` and the host services (`ngfxe-host`) only (the tools-track rule), so
//! the tools track never reaches the emulator through its tests.
//!
//! - [`corpus`]: the data roots, each by its one variable — a root that is set but missing is an error, defaults are
//!   siblings of the repository, the cache's the user's cache directory — and `SHA256SUMS` verification ([`sums`], with
//!   [`sums::sha16`], the 16 hex digits a golden pins a digest by); the die resolver ([`corpus::die_or_why`]: a
//!   build's die in `ngfxe factory`'s cache, its newest revision's; [`corpus::die_or_file`], a development program's
//!   die named by a file or a build).
//! - [`trial`]: loud skips: corpus trials run as `libtest-mimic` trials (`harness = false`); a trial whose input is
//!   absent is *ignored* with the reason in its name, or fails when `NGFXE_REQUIRE_CORPUS` is set; a trial that ran
//!   zero checks fails.
//! - [`synth`]: synthetic fixtures built in code from the measured formats, never cut from firmware, never sharing code
//!   with the parsers they feed; every builder names the measurement that validates its spec.
//! - [`reference`](mod@reference): deliberately naive re-derivations of the checksums whose fast forms are risky.
//! - [`scratch`]: temporary directories outside every git tree, one maker for the trials' and the A/B's; a trial's
//!   [`scratch::TempDir`] stays where the test failed or its keep switch is on.
//! - [`singlestep`]: the SingleStepTests/ARM7TDMI dataset read (its files, its container, a vector's state layout and
//!   memory image), for the ARM core's trial and the translator's; each loads a state into its own core.
//! - [`golden`]: reads of committed repository files, the hash-only TSV goldens' rows read and held (any golden's as
//!   fields, [`golden::table`]; the two both tracks read typed, [`golden::layings`] and [`golden::mcu_facts`]), and the
//!   record sink trials re-record goldens through (`NGFXE_TRIAL_RECORD`).
//! - [`files`]: the file access trials need and the libraries' tests may not do themselves (the host boundary): reads,
//!   directory walks, one member of an archive zip.
//! - [`fw`]: what the VFS does for the format layer, for the tests that may not depend on it: the probe windows, the
//!   formats that claim bytes, an entry read whole (a shared stream decoded once, a chunked one by the caller's codec)
//!   and held to the digest its container lists.
//! - [`glob`]: globs over `/`-separated paths, segment by segment ([`glob::glob_match`]), the matcher of xtask's
//!   checks (repository paths) and of the A/B's moves (its run root's paths).
//! - [`rng`]: explicit, replayable seeds (`NGFXE_TEST_SEED`); synthetic secrets are generated at run time, e.g.
//!   [`imei::synthetic`].
//! - [`generated`]: a generator kept by its own crate's tests — `<name>_is_current` holds the generated files to their
//!   fresh text, `write_<name>` (ignored) writes them, `cargo xtask gen` runs the pair.
//! - [`report`]: a development program's report, in the words `cargo xtask`'s checks print theirs, which xtask reads
//!   back from the programs it starts.
//! - [`http`]: HTTP servers on loopback: a published folder (byte ranges, no content coding), fixed answers by path.
//! - [`web_stamp`]: the web build's stamp — what it was built from, uncommitted edits included — which
//!   `cargo xtask web` writes and the GUI suites hold a build to.
//! - [`console`]: what a program run in process prints, held for the test to read ([`console::Buf`], a console's
//!   stream shared by its clones).
//! - [`cpu`]: the host's CPU clocks the bench's and the lab's A/Bs read (the process's and the thread's CPU time, the
//!   thread's cycles), `None` where the host has none, and the wall clock since the process first asked
//!   ([`cpu::since_start`]); the crate's one module with `unsafe`.
//! - [`device`]: a host device two tests must not open at once (a camera the machine's processes share), held by a lock
//!   of the operating system in the user's ngfxe folder while a test has it open ([`device::hold`]).
//! - [`own_desktop`]: a program run on a Windows desktop of its own, so that no window of it is on the person's screen.
//!
//! The environment is read only where the host may be touched (`docs/architecture/overview.md#host-boundary`: the host
//! crates, the app libraries' native layers, the apps and the development packages, this crate among them). Nothing
//! here writes inside the checkout but [`generated`], for a `write_<name>` test.

pub mod console;
pub mod corpus;
pub mod cpu;
pub mod device;
pub mod files;
pub mod fw;
pub mod generated;
pub mod glob;
pub mod golden;
pub mod http;
pub mod imei;
pub mod own_desktop;
pub mod reference;
pub mod report;
pub mod rng;
pub mod scratch;
pub mod singlestep;
pub mod sums;
pub mod synth;
pub mod trial;
pub mod web_stamp;

pub use corpus::{Corpus, Root, RootError};
pub use rng::Rng;
pub use trial::Checks;

/// Limits for fuzzing and hostile-input tests: a 64 MiB decoder working set, depth 8, 10,000 entries.
#[must_use]
pub fn fuzz_limits() -> ngfxe_fw_core::Limits {
    ngfxe_fw_core::Limits {
        max_depth: 8,
        max_entries: 10_000,
        node_bytes: 256 << 20,
        session_bytes: 512 << 20,
        decoder_working_set: 64 << 20,
        ..ngfxe_fw_core::Limits::desktop()
    }
}
