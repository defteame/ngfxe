// SPDX-License-Identifier: MPL-2.0

//! `ngfxe irda …`: a PC with an IrDA port in front of the phone's (`--ir-tcp`), its flows (`ngfxe_pc_tcp::irda`):
//!
//! - `receive`: infrared on — answer the phone's discovery, take its connection, tell its IAS query where OBEX is,
//!   and keep what it pushes (Gallery › Options › Send › Via infrared) in `--out`;
//! - `send FILE`: push FILE (a vCard, a picture) to the phone — discover it, connect, ask its IAS where its OBEX server
//!   is, OBEX PUT. `--name` is the name it goes under: RM-37 takes a picture only named as PC Suite names it,
//!   `predefgallery/predefgraphics/NAME`.
//! - `login`: a Symbian phone connects to a computer by itself while its infrared is on, the way it reached the maker's
//!   PC software (mRouter): take that connection, and say what the phone tells of itself.
//! - `gateway`: the phone's infrared for PC tools that have none ([`gateway`]).
//!
//! The protocol log goes to stderr (`--quiet` silences it, `--raw` adds every byte heard); the result goes to
//! stdout, as JSON with `--json`. Exit: 0 an object went across; 1 it did not; 2 usage; 3 `--out` inside a git work
//! tree (what a phone pushes may be Nokia content, which never lands in one).

mod gateway;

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
    /// Wall seconds: how long `send` looks for the phone [default: 150], and `receive` waits in all [default: 600]
    #[arg(long, value_name = "S")]
    timeout: Option<f64>,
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
    /// Take the connection a Symbian phone makes to a computer, and say what it tells of itself
    Login {
        #[command(flatten)]
        air: Air,
        /// Wall seconds to keep the phone logged in
        #[arg(long, value_name = "S", default_value_t = 0.0)]
        hold: f64,
    },
    /// Give PC tools that have no infrared the phone's: Gammu (proxyphonet), obexftp (-n)
    Gateway(gateway::GatewayArgs),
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

/// How long `receive` waits for the whole exchange, wall seconds.
const RECEIVE_S: f64 = 600.0;
/// How long `login` waits for the phone to log in, wall seconds.
const LOGIN_S: f64 = 600.0;
/// How long `send` looks for the phone, wall seconds: a phone's infrared switches itself off after about two minutes
/// with no connection (119 to 187 s by build), so a phone not found by then has it off.
const SEND_S: f64 = 150.0;

/// What `send` says as it starts to look for the phone.
const LOOKING: &str = "looking for the phone. Switch its infrared on now: Menu › Settings › Connectivity › \
                       Infrared, or Menu › Connectivity › Infrared. It switches itself off after about 2 minutes.";

/// What else to say of a refused push: a phone that files pictures, tones and Java apps by their place takes them only
/// under a name that says it.
const BY_PLACE: &str = "Some phones take a file only by the name of its place: try --name \
                        predefgallery/predefgraphics/NAME for a picture, predefgallery/predeftones/NAME for a tone, \
                        predefjava/predefgames/NAME for a Java app.";

/// A seed from the clock and the process, when none is given.
fn seed(given: Option<u64>) -> u64 {
    given.unwrap_or_else(|| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        t ^ (u64::from(std::process::id()) << 32)
    })
}

/// A line of a protocol log.
fn stderr_line(l: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{l}");
}

/// The command.
pub(crate) fn main(cmd: Cmd, con: &mut Console) -> u8 {
    let air = match &cmd {
        Cmd::Receive { air, .. } | Cmd::Login { air, .. } | Cmd::Send { air, .. } => air,
        Cmd::Gateway(g) => return gateway::main(g, con),
    };
    if ngfxe_pc_tcp::wire::split_addr(&air.tcp).is_none() {
        con.line(To::Err, &format!("ngfxe irda: {}: want [HOST:]PORT", air.tcp));
        return exit::USAGE;
    }
    let log: Option<irda::Log> = if air.quiet { None } else { Some(Box::new(stderr_line)) };
    let opts = Options {
        seed: seed(air.seed),
        log,
        raw: air.raw,
    };
    let timeout = ngfxe_pc_tcp::wire::secs(air.timeout.unwrap_or(match &cmd {
        Cmd::Receive { .. } | Cmd::Gateway(_) => RECEIVE_S,
        Cmd::Login { .. } => LOGIN_S,
        Cmd::Send { .. } => SEND_S,
    }));
    let json = air.json;
    let r: Result<bool, Error> = match &cmd {
        Cmd::Gateway(_) => Ok(true), // served above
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
        Cmd::Login { air, hold } => {
            let log: Option<irda::Log> = if air.quiet { None } else { Some(Box::new(stderr_line)) };
            irda::connect(&air.tcp)
                .map_err(Error::Io)
                .and_then(|w| irda::login(w, timeout, ngfxe_pc_tcp::wire::secs(*hold), opts, log))
                .map(|d| {
                    out_result(con, &d, json);
                    true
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
            if !air.quiet {
                con.line(To::Err, &format!("ngfxe irda: {LOOKING}"));
            }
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
            // Bad Request to a plain name, as the phones that file by place answer it
            if matches!(&e, Error::Refused(what, obex::BAD_REQUEST) if !what.contains("predef")) {
                con.line(To::Err, BY_PLACE);
            }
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
