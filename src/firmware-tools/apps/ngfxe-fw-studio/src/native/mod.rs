// SPDX-License-Identifier: MPL-2.0

//! The native studio: the command line, the headless `--out` (the core in this process behind the `LocalBackend`,
//! `crate::backend::local`), and what the desktop window runs over: the core on its own thread (`core_thread`) and the
//! host's files (`host`). The window itself (Tauri, feature `shell`) is the binary's (`src/shell/`), handed to
//! [`main_with`], so the library's tests run without one.
//!
//! ```text
//! ngfxe-fw-studio [PATH[#NODE]…] [--tab V] [--data DIR]         the window, the files open, a node shown
//! ngfxe-fw-studio PATH[#NODE] --out FILE [--reveal-unit-data]  the node's bytes (whole file without #NODE), headless
//! ```
//!
//! `NODE` is a VFS path: whole (`final.nor!/…`) or from the file on (`!/@overlay!/Disk1/@is/x`). An output (`--out`,
//! an export) is refused inside a git work tree unless `--allow-git-tree`, and never overwrites a file unless
//! `--replace` (or, for an export, the save dialog asked the person). Unit data are masked unless `--reveal-unit-data`
//! (consent for the named nodes, never kept). Exit codes: 0 ok, 1 failure, 2 usage.

pub mod core_thread;
pub mod host;

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, Instant};

use clap::{CommandFactory, FromArgMatches, Parser};
use ngfxe_fw_proto::studio::JobState;

use crate::backend::local::LocalBackend;
use crate::model::explorer::{Dest, Explorer};
use crate::model::paths::DeepLink;
use host::{delivered, write_file};

/// The views `--tab` names (the page's `?tab=`).
const TABS: [&str; 3] = ["details", "hex", "die"];

/// `ngfxe-fw-studio`'s command line.
#[derive(Parser, Debug)]
#[command(
    name = "ngfxe-fw-studio",
    version,
    about = "Firmware studio: explore installers, packages, containers and DCT-4 dies"
)]
pub(crate) struct Cli {
    /// Files to open, each with the node to show after `#` (a VFS path)
    #[arg(value_name = "PATH[#NODE]")]
    inputs: Vec<String>,
    /// Write the first input's node (the whole file without #NODE) to FILE, headless
    #[arg(long, value_name = "FILE")]
    out: Option<PathBuf>,
    /// The view to show: details, hex or die
    #[arg(long, value_name = "VIEW")]
    tab: Option<String>,
    /// Reveal the named nodes' unit data for this run (never kept)
    #[arg(long)]
    reveal_unit_data: bool,
    /// Print the open → tree times (JSON) after --out
    #[arg(long)]
    measure: bool,
    /// Allow --out and the window's exports inside a git work tree
    #[arg(long)]
    allow_git_tree: bool,
    /// Replace an existing --out
    #[arg(long)]
    replace: bool,
    /// Keep the recent inputs under DIR/studio and the web view's profile under DIR/studio-webview
    #[arg(long, value_name = "DIR")]
    data: Option<PathBuf>,
}

/// What the window is started with (the command line's window half).
#[derive(Clone, Debug, Default)]
pub struct Start {
    /// The inputs to open (`PATH[#NODE]`).
    pub inputs: Vec<String>,
    /// The view shown first (`details`, `hex`, `die`).
    pub tab: Option<String>,
    /// `--data DIR`.
    pub data: Option<PathBuf>,
    /// `--allow-git-tree`.
    pub allow_git_tree: bool,
}

/// The program over its arguments (the program's name first): `--out` headless, otherwise `window` (the binary's
/// desktop program) until it closes. A refused command line is printed, and also given to `refuse` (the binary's
/// message box) unless the run is a headless `--out`, which must never wait on a message box.
#[must_use]
pub fn main_with(args: Vec<OsString>, window: &dyn Fn(Start) -> Result<(), String>, refuse: &dyn Fn(&str)) -> ExitCode {
    let headless = args
        .iter()
        .any(|a| a.to_str().is_some_and(|a| a == "--out" || a.starts_with("--out=")));
    let cli = match Cli::command()
        .try_get_matches_from(args)
        .and_then(|m| Cli::from_arg_matches(&m))
    {
        Ok(c) => c,
        Err(e) => {
            let _ = e.print();
            if !e.use_stderr() {
                return ExitCode::SUCCESS;
            }
            if !headless {
                refuse(&e.render().to_string());
            }
            return ExitCode::from(2);
        }
    };
    let tab = match cli.tab.as_deref() {
        None => None,
        Some(t) if TABS.contains(&t) => Some(t.to_owned()),
        Some(t) => {
            let why = format!("--tab {t}: details, hex or die");
            eprintln!("ngfxe-fw-studio: {why}");
            if !headless {
                refuse(&why);
            }
            return ExitCode::from(2);
        }
    };
    let r = if let Some(out) = &cli.out {
        export(&cli, out)
    } else {
        window(Start {
            inputs: cli.inputs.clone(),
            tab,
            data: cli.data.clone(),
            allow_git_tree: cli.allow_git_tree,
        })
    };
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ngfxe-fw-studio: {e}");
            ExitCode::from(1)
        }
    }
}

/// The die cache whose `dies/` the File menu offers (`roots::existing_cache`).
#[must_use]
pub fn cache_root() -> Option<PathBuf> {
    ngfxe_fw_host::roots::existing_cache().ok()
}

/// A clock in milliseconds from now (the explorer's timings).
pub(crate) fn clock() -> Box<dyn Fn() -> f64> {
    let t0 = Instant::now();
    Box::new(move || t0.elapsed().as_secs_f64() * 1_000.0)
}

/// Opens the inputs as deep links.
pub(crate) fn open_inputs(e: &mut Explorer, inputs: &[String]) {
    for i in inputs {
        e.open_link(DeepLink::parse(i));
    }
}

/// The selection's path once the first input's node (or root) is selected and interpreted.
fn target_ready(e: &Explorer) -> bool {
    e.selection()
        .and_then(|s| e.node(s.path()))
        .is_some_and(|n| n.interpreted())
        && e.idle()
}

/// `--out`: the first input's node written, headless.
fn export(cli: &Cli, out: &Path) -> Result<(), String> {
    let first = cli.inputs.first().ok_or("--out needs an input")?;
    let mut e = Explorer::new(Box::new(LocalBackend::native(None)?));
    e.set_clock(clock());
    open_inputs(&mut e, std::slice::from_ref(first));
    let t = Instant::now();
    let limit = Duration::from_secs(600);
    while !target_ready(&e) {
        e.poll();
        if t.elapsed() > limit {
            return Err(String::from("the input did not open in time"));
        }
        if e.roots().is_empty() && e.idle() {
            return Err(e.notice().unwrap_or("cannot open the input").to_owned());
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let path = e.selection().map(|s| s.path().to_owned()).unwrap_or_default();
    if cli.reveal_unit_data {
        e.set_reveal(&path, true);
    }
    let id = e
        .export(Dest::File(out.display().to_string()), cli.reveal_unit_data)
        .ok_or("the node has no bytes to write (a directory or a set view)")?;
    let mut written = None;
    while written.is_none() {
        e.poll();
        for f in e.take_finished() {
            let r = match &f.dest {
                Dest::File(p) => {
                    write_file(Path::new(p), &f.bytes, cli.replace, cli.allow_git_tree).map(|()| delivered(&f, p))
                }
                Dest::Download => Err(String::from("a download on the desktop")),
            };
            e.saved(f.id, r.clone());
            if f.id == id {
                written = Some(r?);
            }
        }
        match e.jobs.iter().find(|j| j.id == id).map(|j| j.state.clone()) {
            Some(JobState::Failed { why }) => return Err(why),
            Some(JobState::Cancelled) => return Err(String::from("cancelled")),
            _ => {}
        }
        if t.elapsed() > limit {
            return Err(String::from("the export did not finish in time"));
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    println!("ngfxe-fw-studio: {}", written.unwrap_or_default());
    if cli.measure {
        print_timings(&e);
    }
    Ok(())
}

pub(crate) fn print_timings(e: &Explorer) {
    let v: Vec<serde_json::Value> = e
        .timings
        .iter()
        .map(|t| serde_json::json!({"root": t.root, "open_to_tree_ms": t.open_to_tree_ms}))
        .collect();
    let trace: Vec<serde_json::Value> = e
        .trace
        .iter()
        .map(|(m, s, d)| serde_json::json!({"method": m, "sent_ms": s, "done_ms": d}))
        .collect();
    println!("{}", serde_json::json!({"timings": v, "trace": trace}));
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_host::roots;

    /// The File menu offers the dies where `ngfxe factory` lays them: with no `NGFXE_CACHE`, the user's cache folder.
    #[test]
    fn the_die_cache_is_where_the_factory_lays_the_dies() {
        if roots::read_env("NGFXE_CACHE").is_none() {
            assert_eq!(super::cache_root(), roots::cache().ok());
            assert_eq!(super::cache_root(), roots::user_cache().ok());
        }
    }
}
