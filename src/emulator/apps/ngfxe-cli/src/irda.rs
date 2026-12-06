// SPDX-License-Identifier: MPL-2.0

//! `ngfxe irda …`: a PC with an IrDA port in front of the phone's (`--ir-tcp`), its flows (`ngfxe_pc_tcp::irda`):
//!
//! - `receive`: infrared on — answer the phone's discovery, take its connection, tell its IAS query where OBEX is,
//!   and keep what it pushes (Gallery › Options › Send › Via infrared) in `--out`;
//! - `send FILE`: push FILE (a vCard, a picture) to the phone — discover it, connect, ask its IAS where its OBEX server
//!   is, OBEX PUT. `--name` is the name it goes under: RM-37 takes a picture only named as PC Suite names it,
//!   `predefgallery/predefgraphics/NAME`.
//!
//! The protocol log goes to stderr (`--quiet` silences it, `--raw` adds every byte heard); the result goes to
//! stdout, as JSON with `--json`. Exit: 0 an object went across; 1 it did not; 2 usage; 3 `--out` inside a git work
//! tree (what a phone pushes may be Nokia content, which never lands in one).

use std::io::Write as _;
use std::path::PathBuf;

use ngfxe_host::console::{Console, To};
use ngfxe_pc_tcp::irda::{self, Error, Options, obex};

use crate::exit;

/// Where the air is, and how the peer talks.
#[derive(clap::Args, Debug)]
pub(crate) struct Air {
    /// The phone's air: `--ir-tcp`'s address, [HOST:]PORT (host 127.0.0.1)
    #[arg(long, value_name = "[HOST:]PORT")]
    tcp: String,
    /// The whole exchange's limit, wall seconds
    #[arg(long, value_name = "S", default_value_t = 600.0)]
    timeout: f64,
    /// No protocol log
    #[arg(long)]
    quiet: bool,
    /// Every byte heard, in hex, in the protocol log
    #[arg(long)]
    raw: bool,
    /// Print the result as JSON
    #[arg(long)]
    json: bool,
    /// The seed of the peer's device and connection addresses (default: from the clock)
    #[arg(long, value_name = "N")]
    seed: Option<u64>,
}

/// `ngfxe irda`'s commands.
#[derive(clap::Subcommand, Debug)]
pub(crate) enum Cmd {
    /// A PC with infrared on: take what the phone sends, keep it in --out
    Receive {
        #[command(flatten)]
        air: Air,
        /// Where to keep what arrives (outside any git work tree)
        #[arg(long, value_name = "DIR", default_value = ".")]
        out: PathBuf,
    },
    /// Push FILE (a vCard, a picture) to the phone
    Send {
        #[command(flatten)]
        air: Air,
        /// The object
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// The OBEX Name it goes under (default: the file's name)
        #[arg(long)]
        name: Option<String>,
        /// OBEX packets no larger than this (the phone's own limit applies)
        #[arg(long, value_name = "BYTES", default_value_t = 65535)]
        obex_max: usize,
    },
}

/// A seed from the clock and the process, when none is given.
fn seed(given: Option<u64>) -> u64 {
    given.unwrap_or_else(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        t ^ (u64::from(std::process::id()) << 32)
    })
}

/// The command.
pub(crate) fn main(cmd: Cmd, con: &mut Console) -> u8 {
    let air = match &cmd {
        Cmd::Receive { air, .. } | Cmd::Send { air, .. } => air,
    };
    if ngfxe_pc_tcp::wire::split_addr(&air.tcp).is_none() {
        con.line(To::Err, &format!("ngfxe irda: {}: want [HOST:]PORT", air.tcp));
        return exit::USAGE;
    }
    let log: Option<irda::Log> = if air.quiet {
        None
    } else {
        Some(Box::new(|l: &str| {
            let _ = writeln!(std::io::stderr().lock(), "{l}");
        }))
    };
    let opts = Options {
        seed: seed(air.seed),
        log,
        raw: air.raw,
    };
    let timeout = ngfxe_pc_tcp::wire::secs(air.timeout);
    let json = air.json;
    let r: Result<bool, Error> = match &cmd {
        Cmd::Receive { air, out } => {
            if ngfxe_host::files::inside_git_tree(out) {
                con.line(
                    To::Err,
                    &format!(
                        "ngfxe irda: refusing to keep what the phone sends in {}: it is inside a git work tree",
                        out.display()
                    ),
                );
                return exit::REJECTED;
            }
            let mut keep = |name: &str, body: &[u8]| -> std::io::Result<String> {
                std::fs::create_dir_all(out)?;
                let path = out.join(obex::base_name(name));
                std::fs::write(&path, body)?;
                Ok(path.display().to_string())
            };
            irda::connect(&air.tcp)
                .map_err(Error::Io)
                .and_then(|w| irda::receive(w, timeout, opts, &mut keep))
                .map(|res| {
                    let ok = !res.received.is_empty();
                    out_result(con, &res, json);
                    ok
                })
        }
        Cmd::Send {
            air,
            file,
            name,
            obex_max,
        } => {
            let data = match std::fs::read(file) {
                Ok(d) => d,
                Err(e) => {
                    con.line(To::Err, &format!("ngfxe irda: {}: {e}", file.display()));
                    return exit::FAILURE;
                }
            };
            let name = name.clone().unwrap_or_else(|| {
                file.file_name()
                    .map_or_else(|| String::from("object.bin"), |n| n.to_string_lossy().into_owned())
            });
            irda::connect(&air.tcp)
                .map_err(Error::Io)
                .and_then(|w| irda::send(w, &data, &name, timeout, *obex_max, opts))
                .map(|res| {
                    let ok = res.sent.is_some();
                    out_result(con, &res, json);
                    ok
                })
        }
    };
    match r {
        Ok(true) => exit::OK,
        Ok(false) => exit::FAILURE,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe irda: {e}"));
            exit::FAILURE
        }
    }
}

/// The result on stdout: JSON (`--json`, one space an indent), or one line.
fn out_result<T: serde::Serialize>(con: &mut Console, res: &T, json: bool) {
    if json {
        crate::json::print(con, res, true);
    } else {
        crate::json::line(con, res);
    }
}
