// SPDX-License-Identifier: MPL-2.0

//! The firmware-tools command line (identify, extract, decrypt, mcu, pm, fs, die, census). The program is `ngfxe-fw`;
//! its verbs run over the facade (`ngfxe-fw-facade`) and the tools' host services (`ngfxe-fw-host`), and the `mcu`
//! verbs also print the image crates' facts (`ngfxe-fw-mcu`, `ngfxe-fw-analyze`).
//!
//! | Verb | Prints or writes |
//! |---|---|
//! | `identify INPUT…` | format and outcome, plus facts: an MCU image's or die's identity, entry, MCU span, PPM base and checksum; a Phoenix container's role, records, `C2`/`C3`, CPU base and erase areas; a pack's (container or window) letter, banner and languages (pack name, Nokia's number, tag, English and own name), or a content pack's files |
//! | `extract INPUT -o DIR` | a container's entries under `DIR` (never overwriting) |
//! | `decrypt INPUT -o IMG` | a Phoenix MCU container decrypted and verified; a user key file tried as a candidate; with `--mcu`, a data file of that image's build; the key never printed |
//! | `mcu checksum\|tables\|landmarks IMG` | the MCU checksum; the PM type directory and the UEM driver's tables; the RW record and the landmark set resolved |
//! | `mcu dsp IMG [--census]` | the DSP image: region, vectors and classes, the reset handler's tables, `IVPD`/`IVPH`, `main`; a decrypted WD2 core's program through its DSP's window, the block the MCU copies and every byte by what claims it; with `--census` (a DCT-4 image's) the Lead3 descent, coverage, the port, MMR and status-register census, the MDI and the call chains to its first traffic (public) |
//! | `mcu tiku-dsp IMG [--census]` | a TIKU image's two DSP programs: where each lies, what the MCU hands each DSP, what each DSP's loaders load, the A-DSP's section table checked against its XOR-16s, every program byte by who claims it; with `--census` the descent, every byte classed and every dense run placed (public) |
//! | `mcu tiku-chip IMG` | a TIKU image's chip tables as a draft: the blocks and their extents, the interrupt banks and sources, the timers and their clocks, the early pad settings, the pins, the power chip's slots and the flash parts (public) |
//! | `pm read\|import` | a `.pm` described (never its values); a `.pm` or a virgin store written as an MCU image's flat PMM |
//! | `fs list\|extract\|compare DIE` | a phone's files in a die: listed, written out, compared with a UCP window |
//! | `die assemble\|lay\|unscramble` | the static die; the laid die, as `ngfxe run` lays it (`--steps 0 --nor-out`); the flash image of a phone's NOR read off the chip, its MCU decrypted as the factory decrypts an installer's and every other byte as read |
//! | `census [ROOT]` | a library walked: every package opened, every image identified, decrypted in memory where a profile serves it, and probed; JSON lines per package and per image under the census directory, resumable; `--summary` the per-product-type roll-up, `--export` its tab-separated form, `--export-all` the catalog's four exports, `--check` the records against their schema |
//!
//! Inputs are host paths, or VFS paths into them (`installer.exe!/@overlay!/Disk1/@is/rh2040pra04.080`). Outputs are
//! never written inside a git work tree (unless `--allow-git-tree`) or over a file (unless `--replace`); a file is
//! written under a temporary sibling name and renamed. `--json` prints one JSON document
//! (`"schema": "ngfxe.fw.<verb>/1"`). Keys (private) and `.pm` values (unit data) are never printed.
//!
//! The NFP key (secret) is the one line of the file `--nfp-key-file` or `NGFXE_NFP_KEY_FILE` names. It is held in memory
//! and offered to every operation, which takes it only when it matches the known fingerprint and the check bytes, so a
//! CDMA NFP package's members read and extract. A key file that cannot be read is a usage error before any verb runs.
//!
//! Exit codes: 0 ok, 1 failure (a check failed), 2 usage, 3 rejected, unsupported or not found, 4 partial,
//! 5 cancelled, 6 limit, 77 skipped for want of a library (`census` with no root).
//!
//! [`main_with`] is the whole program over two writers; `main` hands it the process's arguments and streams.

mod census;
mod die;
mod image;
mod io;
mod mcu;
mod pmfs;

use std::ffi::OsString;
use std::io::Write;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use ngfxe_fw_core::StatusCode;
use serde_json::Value;

/// The exit codes, shared with `ngfxe` through the tools' host services.
use ngfxe_fw_host::exit;

/// The exit code of a facade error.
#[must_use]
pub fn exit_of(e: &ngfxe_fw_core::Error) -> u8 {
    match e.status() {
        StatusCode::InvalidArg => exit::USAGE,
        StatusCode::Mismatch => exit::FAILURE,
        StatusCode::Limit | StatusCode::NoMem => exit::LIMIT,
        StatusCode::Cancelled => exit::CANCELLED,
        StatusCode::Format
        | StatusCode::Unsupported
        | StatusCode::FeatureDisabled
        | StatusCode::Rejected
        | StatusCode::Encrypted
        | StatusCode::KeyRequired
        | StatusCode::NotFound => exit::REJECTED,
        StatusCode::Io | StatusCode::State | StatusCode::Internal => exit::FAILURE,
    }
}

/// `ngfxe-fw`'s command line.
#[derive(Parser, Debug)]
#[command(
    name = "ngfxe-fw",
    bin_name = "ngfxe-fw",
    version,
    about = "The firmware tools: identify, extract, decrypt, the MCU, PM, files and die verbs, and the library census",
    disable_help_subcommand = true
)]
struct Cli {
    /// One JSON document on stdout instead of text
    #[arg(long, global = true)]
    json: bool,
    /// Allow outputs inside a git work tree
    #[arg(long, global = true)]
    allow_git_tree: bool,
    /// A file holding the NFP key on one line (default: NGFXE_NFP_KEY_FILE); never printed
    #[arg(long, global = true, value_name = "FILE")]
    nfp_key_file: Option<std::path::PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Identify files or VFS nodes: the format, and the facts of an MCU image, die, Phoenix container or pack
    Identify {
        /// Host paths, or VFS paths into them (`FILE!/inner/path`)
        #[arg(value_name = "INPUT", required = true)]
        inputs: Vec<String>,
    },
    /// Write a container's entries under a directory (never overwriting)
    Extract {
        /// A host path or a VFS path
        #[arg(value_name = "INPUT")]
        input: String,
        /// The output directory
        #[arg(short, long, value_name = "DIR")]
        out: std::path::PathBuf,
        /// Every file in one directory instead of the tree
        #[arg(long)]
        flat: bool,
    },
    /// Decrypt and verify a Phoenix MCU container (no output unless a key verifies)
    Decrypt {
        /// The container: a host path or a VFS path into an installer
        #[arg(value_name = "INPUT")]
        input: String,
        /// The plaintext image to write
        #[arg(short, long, value_name = "IMG")]
        out: std::path::PathBuf,
        /// A file holding a user key (four hex digits), tried last
        #[arg(long, value_name = "FILE")]
        key_file: Option<std::path::PathBuf>,
        /// INPUT is a data file (a language pack) the phone reads enciphered: the container of its build's MCU image,
        /// whose key it shares
        #[arg(long, value_name = "FLS", conflicts_with = "key_file")]
        mcu: Option<String>,
        /// Replace an existing output
        #[arg(long)]
        replace: bool,
    },
    /// MCU image facts
    Mcu {
        #[command(subcommand)]
        cmd: mcu::McuCmd,
    },
    /// Permanent memory: describe a .pm, write a flat PMM
    Pm {
        #[command(subcommand)]
        cmd: pmfs::PmCmd,
    },
    /// A phone's files in a die
    Fs {
        #[command(subcommand)]
        cmd: pmfs::FsCmd,
    },
    /// Assemble or lay a die
    Die {
        #[command(subcommand)]
        cmd: die::DieCmd,
    },
    /// Walk a firmware library: identify, decrypt (in memory) and probe every package's images; roll up per product
    /// type; check the records
    Census(census::CensusArgs),
}

/// What every command writes to and is told globally.
pub(crate) struct Ctx<'a> {
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    /// `--json`.
    pub(crate) json: bool,
    /// `--allow-git-tree`.
    pub(crate) allow_git_tree: bool,
    /// The run's keys (the NFP key), offered to every operation.
    pub(crate) keys: std::sync::Arc<io::Keys>,
}

impl Ctx<'_> {
    /// A line on stdout.
    pub(crate) fn line(&mut self, s: &str) {
        let _ = writeln!(self.out, "{s}");
    }

    /// A line on stderr.
    pub(crate) fn eline(&mut self, s: &str) {
        let _ = writeln!(self.err, "{s}");
    }

    /// A JSON document on stdout.
    pub(crate) fn doc(&mut self, v: &Value) {
        let _ = writeln!(self.out, "{}", serde_json::to_string_pretty(v).unwrap_or_default());
    }

    /// A failure: its line on stderr (`ngfxe-fw: …`), its exit code.
    pub(crate) fn fail(&mut self, code: u8, what: &str) -> u8 {
        self.eline(&format!("ngfxe-fw: {what}"));
        code
    }
}

/// The program: its arguments (the program's name first) and its two streams; its exit code.
pub fn main_with(args: Vec<OsString>, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let parsed = Cli::command()
        .try_get_matches_from(args)
        .and_then(|m| Cli::from_arg_matches(&m));
    let cli = match parsed {
        Ok(c) => c,
        Err(e) => {
            let text = e.render().to_string();
            let to_err = e.use_stderr();
            let _ = if to_err {
                write!(err, "{text}")
            } else {
                write!(out, "{text}")
            };
            return if to_err { exit::USAGE } else { exit::OK };
        }
    };
    let keys = match io::Keys::load(cli.nfp_key_file.as_deref()) {
        Ok(k) => std::sync::Arc::new(k),
        Err(e) => {
            let _ = writeln!(err, "ngfxe-fw: {e}");
            return exit::USAGE;
        }
    };
    let mut cx = Ctx {
        out,
        err,
        json: cli.json,
        allow_git_tree: cli.allow_git_tree,
        keys,
    };
    let code = match cli.cmd {
        Cmd::Identify { inputs } => image::identify(&mut cx, &inputs),
        Cmd::Extract { input, out, flat } => image::extract(&mut cx, &input, &out, flat),
        Cmd::Decrypt {
            input,
            out,
            mcu: Some(mcu),
            replace,
            ..
        } => image::decrypt_data(&mut cx, &input, &mcu, &out, replace),
        Cmd::Decrypt {
            input,
            out,
            key_file,
            replace,
            ..
        } => image::decrypt(&mut cx, &input, &out, key_file.as_deref(), replace),
        Cmd::Mcu { cmd } => mcu::main(&mut cx, &cmd),
        Cmd::Pm { cmd } => pmfs::pm(&mut cx, &cmd),
        Cmd::Fs { cmd } => pmfs::fs(&mut cx, &cmd),
        Cmd::Die { cmd } => die::main(&mut cx, &cmd),
        Cmd::Census(args) => census::census(&mut cx, &args),
    };
    let _ = cx.out.flush();
    code
}
