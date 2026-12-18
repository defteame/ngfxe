// SPDX-License-Identifier: MPL-2.0

//! The ngfxe command line: run, identify, files, board, factory, library, images, scenario, snapshot, trace, fbus, irda,
//! skin, bridge.
//!
//! `ngfxe`: the session driven headless, and the tools around it (the commands: README.md). Exit codes: [`exit`].
//!
//! [`main_with`] is the whole program over a [`Console`]; `main` hands it the process's arguments and streams, a test
//! hands it buffers. The tests read the library through [`library::this_computer`], as the factory does.

mod bridge;
mod card;
mod factory;
mod fbus;
mod files;
mod identify;
mod images;
mod irda;
mod json;
pub mod library;
mod run;
mod skin;
mod snapshot;
mod trace;

/// `ngfxe run` on an image of a family being brought up: its options as the parser has them, and the ones the family's
/// node refuses (for the tests).
#[cfg(feature = "tiku")]
pub mod bringup {
    pub use crate::run::bringup::{refusals, run_command};
}

use std::ffi::OsString;

use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use ngfxe_emu_proto::payload::ExitKind;
use ngfxe_host::console::{Console, To};
/// `ngfxe`'s exit codes (the host services' table, shared with the scenario runner).
pub use ngfxe_host::exit;
use ngfxe_scenarios as scenario;

/// The exit code of how a session ended (`ngfxe run`, `ngfxe identify`): 0 done, 2 a malformed option, 3 a file, an
/// image, a machine or a snapshot refused, 1 a failure (a scenario, a model's build, the flash check).
pub(crate) const fn code_of(kind: ExitKind) -> u8 {
    match kind {
        ExitKind::Ok => exit::OK,
        ExitKind::Usage => exit::USAGE,
        ExitKind::Io | ExitKind::Refused | ExitKind::Undecodable | ExitKind::SnapshotRefused => exit::REJECTED,
        ExitKind::ScenarioFailed | ExitKind::Internal | ExitKind::FlashCheckFailed => exit::FAILURE,
    }
}

/// `ngfxe`'s commands.
#[derive(Parser, Debug)]
#[command(
    name = "ngfxe",
    bin_name = "ngfxe",
    version,
    about = "The phone emulator's command line",
    disable_help_subcommand = true
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand, Debug)]
enum Cmd {
    /// Run a phone headless: `ngfxe run IMAGE [options]` (`ngfxe run --help` lists them)
    #[command(disable_help_flag = true)]
    Run {
        /// The image and the options.
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, num_args = 0..)]
        args: Vec<OsString>,
    },
    /// A flash image's identity and entry, and the machine it resolves to
    Identify(identify::Args),
    /// A phone's own files out of its flash image, its phone instance's folder, an exported zip or its memory card: list,
    /// save, export
    Files {
        #[command(subcommand)]
        cmd: files::Cmd,
    },
    /// A memory card's file: a new one, with files on it, or one as a raw image
    Card {
        #[command(subcommand)]
        cmd: card::Cmd,
    },
    /// The boards
    Board {
        #[command(subcommand)]
        cmd: BoardCmd,
    },
    /// D4SN snapshot files
    Snapshot {
        #[command(subcommand)]
        cmd: snapshot::Cmd,
    },
    /// DR4T and LST1 traces
    Trace {
        #[command(subcommand)]
        cmd: trace::Cmd,
    },
    /// The flash image factory: build, list, verify, publish and presign the builds' flash images; list a build's
    /// variants
    Factory {
        #[command(subcommand)]
        cmd: factory::Cmd,
    },
    /// The firmware library index (NGFXE_LIBRARY, else ngfxe-library.tsv beside the corpus root; never in a git work
    /// tree): write or check it
    Library {
        #[command(subcommand)]
        cmd: library::Cmd,
    },
    /// Pre-built flash images from a registry (NGFXE_IMAGE_SERVER, --server): list them, fetch them into the cache
    Images {
        #[command(subcommand)]
        cmd: images::Cmd,
    },
    /// A PC on the phone's FBUS cable (--fbus-tcp): gnokii's and Gammu's sequences, the Level 0-1 probes
    Fbus {
        #[command(subcommand)]
        cmd: fbus::Cmd,
    },
    /// A PC with infrared in front of the phone's (--ir-tcp): receive what it sends, push an object to it
    Irda {
        #[command(subcommand)]
        cmd: irda::Cmd,
    },
    /// The scenario tiers: run, record for review, accept, list, compare
    Scenario {
        #[command(subcommand)]
        cmd: scenario::Cmd,
    },
    /// Relay a web page's host links: TCP for the PC tool, a WebSocket for the page (previewed here or hosted)
    Bridge(bridge::BridgeArgs),
    /// Skin packages: check, pack, unpack, cut out pictures, import or export outlines as SVG
    Skin {
        #[command(subcommand)]
        cmd: skin::Cmd,
    },
}

#[derive(Subcommand, Debug)]
enum BoardCmd {
    /// Every board with its parts and the firmware that may run on it
    List,
}

/// clap's answer (a usage error, `--help`, `--version`), printed as clap prints it; its exit code.
pub(crate) fn clap_exit(con: &mut Console, e: &clap::Error) -> u8 {
    let text = e.render().to_string();
    con.text(if e.use_stderr() { To::Err } else { To::Out }, &text);
    con.flush();
    if e.use_stderr() { exit::USAGE } else { exit::OK }
}

/// The program: its arguments (the program's name first) and its streams; its exit code.
pub fn main_with(args: Vec<OsString>, con: &mut Console) -> u8 {
    let m = match Cli::command().try_get_matches_from(args) {
        Ok(m) => m,
        Err(e) => return clap_exit(con, &e),
    };
    let cli = match Cli::from_arg_matches(&m) {
        Ok(c) => c,
        Err(e) => return clap_exit(con, &e),
    };
    let code = match cli.cmd {
        Cmd::Run { args } => run::main(args, con),
        Cmd::Identify(a) => identify::main(&a, con),
        Cmd::Files { cmd } => files::main(&cmd, con),
        Cmd::Card { cmd } => card::main(&cmd, con),
        Cmd::Board { cmd: BoardCmd::List } => {
            con.text(To::Out, &ngfxe_catalogue::CATALOGUE.board_list());
            exit::OK
        }
        Cmd::Snapshot { cmd } => snapshot::main(&cmd, con),
        Cmd::Trace { cmd } => trace::main(&cmd, con),
        Cmd::Factory { cmd } => factory::main(&cmd, con),
        Cmd::Library { cmd } => library::main(&cmd, con),
        Cmd::Images { cmd } => images::main(&cmd, con),
        Cmd::Fbus { cmd } => fbus::main(cmd, con),
        Cmd::Irda { cmd } => irda::main(cmd, con),
        Cmd::Scenario { cmd } => scenario::main(&cmd, con, &factory::FactoryDies),
        Cmd::Bridge(a) => bridge::bridge(&a, con),
        Cmd::Skin { cmd } => skin::main(&cmd, con),
    };
    con.flush();
    code
}
