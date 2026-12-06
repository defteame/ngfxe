// SPDX-License-Identifier: MPL-2.0

//! `ngfxe trace replay|diff`: an LST1 trace re-executed on the machine's ARM core (mGBA's quirks: every record the
//! trace holds must come out of the core again) and the first difference of two LST1 traces — the session's
//! (`ngfxe_emu_session::trace`: the core, its byte orders and the SoC's silent windows are the machine's, reached
//! through the runtime) — or of two DR4T traces (`ngfxe_emu_instruments::dr4tcmp`, an instrument's) — the comparisons
//! the parity tooling's windows run. Exit codes: 0 (the same, or a replay that held), 1 (a difference, a divergence), 3
//! a file that does not read or is not a trace.

use std::fs::File;
use std::io::{BufReader, Read};

use clap::{Subcommand, ValueEnum};
use ngfxe_bytes::ByteStream;
use ngfxe_emu_instruments::dr4tcmp::{self, Dr4tDiff, tag_name};
use ngfxe_emu_instruments::trace::TraceRec;
use ngfxe_emu_session::trace::{self as lst1, Lst1Diff, Lst1Rec, ReplayStats};
use ngfxe_host::console::{Console, To};
use serde_json::{Value, json};

use crate::exit;

/// The core's byte order.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub(crate) enum Endian {
    /// BE-32 (the DCT-4 MCU)
    Be32,
    /// Little-endian
    Le,
}

/// `ngfxe trace`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum Cmd {
    /// An LST1 trace re-executed on the Rust core: every record it holds must come out again
    Replay {
        /// The trace
        #[arg(value_name = "FILE")]
        file: String,
        /// Stop after N instructions
        #[arg(long, value_name = "N", value_parser = count)]
        steps: Option<u64>,
        /// A window the bus treats as decoded but silent, besides the SoC's OSMO trace window: BASE+LEN (repeatable)
        #[arg(long, value_name = "BASE+LEN", value_parser = window)]
        silent: Vec<(u32, u32)>,
        /// The core's byte order
        #[arg(long, value_enum, default_value = "be32")]
        endian: Endian,
        /// As one JSON object
        #[arg(long)]
        json: bool,
    },
    /// The first difference of two DR4T or two LST1 traces
    Diff {
        /// The first trace
        #[arg(value_name = "A")]
        a: String,
        /// The second
        #[arg(value_name = "B")]
        b: String,
        /// As one JSON object
        #[arg(long)]
        json: bool,
    },
}

/// A count as the session's options spell one (K/M/G).
fn count(s: &str) -> Result<u64, String> {
    ngfxe_args::values::count(s).ok_or_else(|| String::from("want a count: 1000, 40K, 1.5M"))
}

fn window(s: &str) -> Result<(u32, u32), String> {
    let (b, l) = s.split_once('+').ok_or_else(|| String::from("want BASE+LEN"))?;
    let v = |t: &str| ngfxe_args::values::address(t).ok_or_else(|| format!("{t}: want a 32-bit value"));
    Ok((v(b)?, v(l)?))
}

/// A file, read in order.
struct FileSource(BufReader<File>);

impl FileSource {
    fn open(path: &str) -> Result<(FileSource, u64), String> {
        let f = File::open(path).map_err(|e| format!("cannot open {path}: {e}"))?;
        let len = f.metadata().map_err(|e| format!("cannot read {path}: {e}"))?.len();
        Ok((FileSource(BufReader::with_capacity(1 << 20, f)), len))
    }
}

impl ByteStream for FileSource {
    fn read(&mut self, out: &mut [u8]) -> Result<usize, String> {
        self.0.read(out).map_err(|e| e.to_string())
    }
}

/// The command.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    let r = match cmd {
        Cmd::Replay {
            file,
            steps,
            silent,
            endian,
            json,
        } => replay(con, file, *steps, silent, *endian, *json),
        Cmd::Diff { a, b, json } => diff(con, a, b, *json),
    };
    r.unwrap_or_else(|why| {
        con.line(To::Err, &format!("ngfxe trace: {why}"));
        exit::REJECTED
    })
}

fn stats_json(s: &ReplayStats) -> Value {
    json!({
        "steps": s.steps, "data": s.data, "events": s.events, "irqs": s.irqs, "fiqs": s.fiqs, "dabts": s.dabts,
        "pabts": s.pabts, "resets": s.resets, "harness": s.harness, "bytes": s.bytes,
    })
}

fn replay(
    con: &mut Console,
    file: &str,
    steps: Option<u64>,
    extra: &[(u32, u32)],
    endian: Endian,
    as_json: bool,
) -> Result<u8, String> {
    let (src, _) = FileSource::open(file)?;
    let endian = match endian {
        Endian::Be32 => lst1::Endian::Be32,
        Endian::Le => lst1::Endian::Le,
    };
    let (s, diverged) = lst1::replay(src, extra, endian, steps)?;
    if as_json {
        crate::json::line(
            con,
            &json!({"file": file, "stats": stats_json(&s), "held": diverged.is_none(), "divergence": diverged}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "{file}: {} instruction(s), {} data record(s), {} event(s) ({} IRQ, {} FIQ, {} data abort(s), {} \
                 prefetch abort(s), {} reset(s)), {} byte(s)",
                s.steps, s.data, s.events, s.irqs, s.fiqs, s.dabts, s.pabts, s.resets, s.bytes
            ),
        );
        match &diverged {
            None => con.line(To::Out, "the core produced every record"),
            Some(d) => con.line(To::Out, &format!("the core and the trace part: {d}")),
        }
    }
    Ok(if diverged.is_none() { exit::OK } else { exit::FAILURE })
}

/// A DR4T record in one line.
fn dr4t_line(r: &TraceRec) -> String {
    let width = usize::from(r.size.clamp(1, 4)) * 2;
    format!(
        "ts={} pc=0x{:08X} lr=0x{:08X} {} {}{} [0x{:08X}] = 0x{:0width$X} flags=0x{:02X} aux=0x{:X}",
        r.ts,
        r.pc,
        r.lr,
        tag_name(r),
        if r.is_write { "W" } else { "R" },
        u32::from(r.size) * 8,
        r.addr,
        r.value,
        r.flags,
        r.aux
    )
}

fn diff(con: &mut Console, a: &str, b: &str, as_json: bool) -> Result<u8, String> {
    let mut magic = [0u8; 4];
    {
        let (mut s, _) = FileSource::open(a)?;
        let mut got = 0;
        while got < 4 {
            let n = s.read(&mut magic[got..])?;
            if n == 0 {
                break;
            }
            got += n;
        }
    }
    match &magic {
        b"DR4T" => dr4t(con, a, b, as_json),
        b"LST1" => lst1(con, a, b, as_json),
        _ => Err(format!("{a} is neither a DR4T nor an LST1 trace")),
    }
}

fn dr4t(con: &mut Console, a: &str, b: &str, as_json: bool) -> Result<u8, String> {
    let (mut fa, la) = FileSource::open(a)?;
    let (mut fb, lb) = FileSource::open(b)?;
    let d = dr4tcmp::compare(&mut fa, la, &mut fb, lb).map_err(|e| {
        let p = if e.which == dr4tcmp::Which::A { a } else { b };
        format!("{p}: {}", e.why)
    })?;
    let show = |r: &Option<TraceRec>| r.as_ref().map_or_else(|| String::from("(ended)"), dr4t_line);
    if as_json {
        let first = match &d.first {
            None => Value::Null,
            Some(Dr4tDiff::Header { what }) => json!({"header": what}),
            Some(Dr4tDiff::Record { index, a, b, fields }) => {
                json!({"index": index, "fields": fields, "a": a.as_ref().map(dr4t_line), "b": b.as_ref().map(dr4t_line)})
            }
        };
        crate::json::line(
            con,
            &json!({"format": "DR4T", "records_a": d.records_a, "records_b": d.records_b, "first": first}),
        );
    } else {
        con.line(
            To::Out,
            &format!("DR4T: {} record(s) in A, {} in B", d.records_a, d.records_b),
        );
        match &d.first {
            None => con.line(To::Out, "the traces are the same"),
            Some(Dr4tDiff::Header { what }) => con.line(To::Out, &format!("the headers differ: {what}")),
            Some(Dr4tDiff::Record { index, a, b, fields }) => {
                let what = if fields.is_empty() {
                    String::from("one trace ends there")
                } else {
                    fields.join(", ")
                };
                con.line(To::Out, &format!("record {index} differs: {what}"));
                con.line(To::Out, &format!("  A: {}", show(a)));
                con.line(To::Out, &format!("  B: {}", show(b)));
            }
        }
    }
    Ok(if d.first.is_none() { exit::OK } else { exit::FAILURE })
}

fn lst1(con: &mut Console, a: &str, b: &str, as_json: bool) -> Result<u8, String> {
    let (fa, _) = FileSource::open(a)?;
    let (fb, _) = FileSource::open(b)?;
    let d = lst1::compare(fa, fb).map_err(|e| {
        let p = if e.which == lst1::Which::A { a } else { b };
        format!("{p}: {}", e.error)
    })?;
    let show = |r: &Option<Lst1Rec>| r.as_ref().map_or_else(|| String::from("(ended)"), Lst1Rec::describe);
    if as_json {
        let first = match &d.first {
            None => Value::Null,
            Some(Lst1Diff::Header { what }) => json!({"header": what}),
            Some(Lst1Diff::Record {
                index,
                instruction,
                pc,
                a,
                b,
            }) => json!({
                "index": index, "instruction": instruction, "pc": pc,
                "a": a.as_ref().map(Lst1Rec::describe), "b": b.as_ref().map(Lst1Rec::describe),
                "differing": match (a, b) { (Some(x), Some(y)) => x.differing(y), _ => Vec::new() },
            }),
        };
        crate::json::line(
            con,
            &json!({"format": "LST1", "records_a": d.records_a, "records_b": d.records_b, "steps_a": d.steps_a,
                    "first": first}),
        );
    } else {
        con.line(
            To::Out,
            &format!(
                "LST1: {} record(s) read from A ({} instruction(s)), {} from B",
                d.records_a, d.steps_a, d.records_b
            ),
        );
        match &d.first {
            None => con.line(To::Out, "the traces are the same"),
            Some(Lst1Diff::Header { what }) => con.line(To::Out, &format!("the headers differ: {what}")),
            Some(Lst1Diff::Record {
                index,
                instruction,
                pc,
                a,
                b,
            }) => {
                con.line(
                    To::Out,
                    &format!(
                        "record {index} differs, in instruction {instruction}{}",
                        pc.map_or_else(String::new, |p| format!(" (pc 0x{p:08X})"))
                    ),
                );
                con.line(To::Out, &format!("  A: {}", show(a)));
                con.line(To::Out, &format!("  B: {}", show(b)));
                if let (Some(x), Some(y)) = (a, b) {
                    for w in x.differing(y) {
                        con.line(To::Out, &format!("    {w}"));
                    }
                }
            }
        }
    }
    Ok(if d.first.is_none() { exit::OK } else { exit::FAILURE })
}
