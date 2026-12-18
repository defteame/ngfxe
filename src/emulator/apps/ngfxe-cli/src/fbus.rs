// SPDX-License-Identifier: MPL-2.0

//! `ngfxe fbus …`: a PC on the phone's FBUS cable (`--fbus-tcp`), its request sequences (`ngfxe_pc_tcp::fbus`):
//! gnokii's or Gammu's identify, gnokii's phonebook read and write and SMS read, the Level 0–1
//! probes, and one request of your own.
//!
//! Output: the result's fields a line each (`name  value`, the value as JSON), or with `--json` the result as one
//! JSON document. Exit: 0 the command's sequence completed; 1 the phone did not answer, or
//! answered something else, or the cable could not be reached; 2 usage.

use std::io::Write as _;

use ngfxe_host::console::{Console, To};
use ngfxe_pc_tcp::fbus::{Dialect, Error, Link, Memory, seq};
use ngfxe_pc_tcp::wire::TcpWire;

use crate::exit;
use crate::json::print;

/// Where the cable is.
#[derive(clap::Args, Debug)]
pub(crate) struct Cable {
    /// The phone's cable: `--fbus-tcp`'s address, [HOST:]PORT (host 127.0.0.1)
    #[arg(long, value_name = "[HOST:]PORT")]
    tcp: String,
    /// Print the result as JSON
    #[arg(long)]
    json: bool,
    /// Print every frame, both ways, on stderr
    #[arg(long)]
    trace: bool,
}

/// Whose identify.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    /// gnokii 0.6.31: `0x1B 07` (GetModel) until answered, then the IMEI and the version
    Gnokii,
    /// Gammu 1.42: `0xD1` (model, firmware) until answered, then PPM, hardware, IMEI, product code, SIM lock, UEM
    Gammu,
}

/// The phonebook's memory.
#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
#[value(rename_all = "UPPER")]
pub(crate) enum Mem {
    /// The phone's memory
    Me,
    /// The SIM's
    Sm,
}

impl Mem {
    fn memory(self) -> Memory {
        match self {
            Mem::Me => Memory::Phone,
            Mem::Sm => Memory::Sim,
        }
    }
}

/// `ngfxe fbus`'s commands.
#[derive(clap::Subcommand, Debug)]
pub(crate) enum Cmd {
    /// Identify the phone as gnokii (default) or Gammu does: product, model, firmware
    Identify {
        #[command(flatten)]
        cable: Cable,
        /// Whose sequence
        #[arg(long = "as", value_enum, default_value = "gnokii")]
        tool: Tool,
        /// How long to keep asking a phone that is still starting, seconds
        #[arg(long, value_name = "S", default_value_t = 300.0)]
        boot_timeout: f64,
    },
    /// Read phonebook locations (gnokii --getphonebook)
    Phonebook {
        #[command(flatten)]
        cable: Cable,
        /// The memory
        #[arg(long, value_enum, default_value = "ME")]
        memory: Mem,
        /// The first location
        #[arg(long, default_value_t = 1)]
        first: u16,
        /// The last location
        #[arg(long, default_value_t = 3)]
        last: u16,
    },
    /// Write one phonebook entry: a name and one general number (gnokii --writephonebook)
    WritePhonebook {
        #[command(flatten)]
        cable: Cable,
        /// The name
        name: String,
        /// The number
        number: String,
        /// The memory
        #[arg(long, value_enum, default_value = "ME")]
        memory: Mem,
        /// The location
        #[arg(long, default_value_t = 1)]
        location: u16,
    },
    /// Read every message of the Inbox (gnokii --getsms IN)
    Sms {
        #[command(flatten)]
        cable: Cable,
    },
    /// The Level 0-1 probes: ACK timing, a bad checksum, the phone's refusals, segmentation
    Conformance {
        #[command(flatten)]
        cable: Cable,
    },
    /// Make the phone ready for another tool when one gets no answer: Gammu after gnokii, gnokii after Gammu, either
    /// after Nokia PC Suite
    Reset {
        #[command(flatten)]
        cable: Cable,
    },
    /// One request and its answer: TYPE and the payload in hex (e.g. `1B 0001000701 00`)
    Send {
        #[command(flatten)]
        cable: Cable,
        /// The message type, hex
        #[arg(value_name = "TYPE")]
        typ: String,
        /// The payload, hex (spaces allowed between arguments)
        #[arg(value_name = "HEX", required = true, num_args = 1..)]
        hex: Vec<String>,
    },
}

/// The payload of `send`: hex digits, two a byte, white space ignored.
fn parse_hex(parts: &[String]) -> Option<Vec<u8>> {
    let s: String = parts.concat().chars().filter(|c| !c.is_whitespace()).collect();
    ngfxe_bytes::hex::unhex_vec(s.as_bytes())
}

/// The message type of `send`: one or two hex digits.
fn parse_type(typ: &str) -> Option<u8> {
    match typ.as_bytes() {
        [d] => ngfxe_bytes::hex::digit(*d),
        _ => ngfxe_bytes::hex::unhex::<1>(typ).map(|[b]| b),
    }
}

/// What a command that reads nothing did: its words, or `{"done": true}`.
fn done(con: &mut Console, words: &str, json: bool) {
    if json {
        print(con, &serde_json::json!({ "done": true }), true);
    } else {
        con.line(To::Out, words);
    }
}

/// The command.
pub(crate) fn main(cmd: Cmd, con: &mut Console) -> u8 {
    let cable = match &cmd {
        Cmd::Identify { cable, .. }
        | Cmd::Phonebook { cable, .. }
        | Cmd::WritePhonebook { cable, .. }
        | Cmd::Sms { cable }
        | Cmd::Conformance { cable }
        | Cmd::Reset { cable }
        | Cmd::Send { cable, .. } => cable,
    };
    let (addr, json, trace) = (cable.tcp.clone(), cable.json, cable.trace);
    if ngfxe_pc_tcp::wire::split_addr(&addr).is_none() {
        con.line(To::Err, &format!("ngfxe fbus: {addr}: want [HOST:]PORT"));
        return exit::USAGE;
    }
    let send = match &cmd {
        Cmd::Send { typ, hex, .. } => {
            let (Some(t), Some(p)) = (parse_type(typ), parse_hex(hex)) else {
                con.line(To::Err, "ngfxe fbus send: want TYPE HEX (hex bytes)");
                return exit::USAGE;
            };
            Some((t, p))
        }
        _ => None,
    };
    let dialect = match &cmd {
        Cmd::Identify { tool: Tool::Gammu, .. } => Dialect::Gammu,
        _ => Dialect::Gnokii,
    };
    let mut link: Link<TcpWire> = match Link::connect(&addr, dialect) {
        Ok(l) => l,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe fbus: {addr}: {e}"));
            return exit::FAILURE;
        }
    };
    if trace {
        link = link.with_trace(Box::new(|l: &str| {
            let _ = writeln!(std::io::stderr().lock(), "{l}");
        }));
    }
    let r: Result<(), Error> = (|| {
        match &cmd {
            Cmd::Identify { tool, boot_timeout, .. } => {
                let t = ngfxe_pc_tcp::wire::secs(*boot_timeout);
                match tool {
                    Tool::Gnokii => print(con, &seq::gnokii_identify(&mut link, t)?, json),
                    Tool::Gammu => print(con, &seq::gammu_identify(&mut link, t)?, json),
                }
            }
            Cmd::Phonebook {
                memory, first, last, ..
            } => {
                let entries = seq::read_phonebook(&mut link, memory.memory(), *first, *last)?;
                if json {
                    print(con, &entries, true);
                } else {
                    for e in &entries {
                        crate::json::line(con, e);
                    }
                }
            }
            Cmd::WritePhonebook {
                name,
                number,
                memory,
                location,
                ..
            } => print(
                con,
                &seq::write_phonebook(&mut link, memory.memory(), *location, name, number)?,
                json,
            ),
            Cmd::Sms { .. } => print(con, &seq::read_sms(&mut link)?, json),
            Cmd::Conformance { .. } => print(con, &seq::conformance(&mut link, Some(seq::SMS_FOLDER_LIST))?, json),
            Cmd::Reset { .. } => {
                seq::reset(&mut link)?;
                done(con, "the phone is ready for another tool", json);
            }
            Cmd::Send { .. } => {
                if let Some((t, p)) = &send {
                    print(con, &seq::exchange(&mut link, *t, p)?, json);
                }
            }
        }
        Ok(())
    })();
    // however it went, the next tool finds the phone ready
    let _ = link.finish();
    drop(link);
    match r {
        Ok(()) => exit::OK,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe fbus: {e}"));
            exit::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_payloads_parse_across_arguments() {
        assert_eq!(
            parse_hex(&[String::from("1B"), String::from("0001 00")]),
            Some(vec![0x1B, 0x00, 0x01, 0x00])
        );
        assert_eq!(parse_hex(&[String::from("1")]), None);
        assert_eq!(parse_hex(&[String::from("zz")]), None);
        assert_eq!(parse_hex(&[String::from("+a")]), None, "no sign");
        assert_eq!(parse_hex(&[]), Some(Vec::new()));
    }

    #[test]
    fn a_type_is_one_or_two_hex_digits() {
        assert_eq!(parse_type("1B"), Some(0x1B));
        assert_eq!(parse_type("d"), Some(0x0D));
        for bad in ["", "+1", "1B0", "0x1", "g"] {
            assert_eq!(parse_type(bad), None, "{bad}");
        }
    }
}
