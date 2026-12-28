// SPDX-License-Identifier: MPL-2.0

//! `ngfxe snapshot info|sections|diff|media|schema`: D4SN files as `ngfxe-emu-state` frames them (`d4sn::File`, read through
//! the session's `snapshot` module).
//!
//! `media` writes the phone's memory as the snapshot holds it, each medium a file of its slot's name (`upp.nor`), which
//! every tool that reads a flash image reads. A snapshot has only what differs from the flash image its run started from,
//! so that image is needed: the one `--flash` names, else the one of the phone instance's folder the snapshot lies in. Of
//! a DiskOnChip it has what differs from the one its phone was made with, read from the file beside that image.
//!
//! A schema names the fields (`schema`): the file beside the snapshot (`FILE.schema.tsv`, as `ngfxe snapshot schema`
//! writes it) or the one `--schema` names; else, when the machine is given after `--` (`ngfxe run`'s arguments), the
//! schema the Rust machine writes for the snapshot, or none when it writes none (another machine, a re-save that is
//! not the file), reported on stderr. `ngfxe snapshot schema FILE -- RUN_ARGS` writes that schema by a zero-step
//! restore: the machine built as `ngfxe run RUN_ARGS` builds it, the snapshot restored and saved again with the schema
//! writer; the re-saved file must equal the snapshot byte for byte and the rows must tile it, or nothing is written.
//! Exit: 0 (`diff`: the same), 1 (`diff`: they differ), 3 a file that does not read or is not a snapshot, or a machine
//! that refuses it.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use clap::Subcommand;
use ngfxe_app_files::native::disk;
use ngfxe_app_model::folder::{MEDIA_DIR, NOR_FILE, REPLAYS_DIR, START_DIE};
use ngfxe_app_shell::{launch, startdie};
use ngfxe_emu_proto::options::SessionOptions;
use ngfxe_emu_session::Session;
use ngfxe_emu_session::snapshot::diff::{self, DiffOptions, Difference};
use ngfxe_emu_session::snapshot::schema::{self, Schema};
use ngfxe_emu_session::snapshot::{self, d4sn};
use ngfxe_host::clock::{HostTime, Native as NativeTime};
use ngfxe_host::console::{Console, To};
use ngfxe_host::files;
use serde_json::{Value, json};

use crate::exit;

/// `ngfxe snapshot`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum Cmd {
    /// A snapshot's header: the step count, the tick, the four identities, its sections
    Info {
        /// The snapshot
        #[arg(value_name = "FILE")]
        file: String,
        /// As one JSON object
        #[arg(long)]
        json: bool,
    },
    /// A snapshot's sections; with a schema, each section's fields and their values
    Sections {
        /// The snapshot
        #[arg(value_name = "FILE")]
        file: String,
        /// Only these sections (default: all)
        #[arg(value_name = "SECTION")]
        only: Vec<String>,
        /// The schema (default: FILE.schema.tsv when it exists)
        #[arg(long, value_name = "TSV")]
        schema: Option<String>,
        /// As one JSON object
        #[arg(long)]
        json: bool,
        /// The machine the snapshot was taken on, as `ngfxe run`'s arguments (the image, the machine's options):
        /// without a schema file, the schema the Rust machine writes for it
        #[arg(last = true, value_name = "RUN_ARGS")]
        run: Vec<OsString>,
    },
    /// Two snapshots section by section: the header, each section's presence and version, the first differing
    /// fields named by A's schema (else B's)
    Diff {
        /// The first snapshot
        #[arg(value_name = "A")]
        a: String,
        /// The second
        #[arg(value_name = "B")]
        b: String,
        /// Differing fields named per section
        #[arg(long, value_name = "N", default_value_t = 1)]
        fields: usize,
        /// The schema (default: A.schema.tsv, else B.schema.tsv, when one exists)
        #[arg(long, value_name = "TSV")]
        schema: Option<String>,
        /// As one JSON object
        #[arg(long)]
        json: bool,
        /// The machine the snapshots were taken on, as `ngfxe run`'s arguments: without a schema file, the schema the
        /// Rust machine writes for A (else B)
        #[arg(last = true, value_name = "RUN_ARGS")]
        run: Vec<OsString>,
    },
    /// The phone's memory as the snapshot holds it: its flash image, and what other media it has
    Media {
        /// The snapshot
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// The folder its files go into (made if missing; never inside a git work tree; nothing is written over)
        #[arg(short, long, value_name = "DIR")]
        out: PathBuf,
        /// The flash image the snapshot was taken on (default: the one in the phone instance's folder it lies in)
        #[arg(long, value_name = "IMAGE")]
        flash: Option<PathBuf>,
    },
    /// The schema of a snapshot: what each byte is -- the section, the primitive that saved it, its field's name -- in
    /// the schema file's format, by the machine that took it
    Schema {
        /// The snapshot
        #[arg(value_name = "FILE")]
        file: String,
        /// Where to write it (default: FILE.schema.tsv; `-` for stdout)
        #[arg(long, value_name = "TSV")]
        out: Option<String>,
        /// The machine the snapshot was taken on, as `ngfxe run`'s arguments (the image and the machine's options,
        /// e.g. `-- --flash IMAGE`); the run's own outputs (--snapshot-at, --trace ...) are left out
        #[arg(last = true, value_name = "RUN_ARGS", required = true)]
        run: Vec<OsString>,
    },
}

/// A refusal: printed, and its exit code.
fn refuse(con: &mut Console, why: &str) -> u8 {
    con.line(To::Err, &format!("ngfxe snapshot: {why}"));
    exit::REJECTED
}

/// The schema file beside `file`.
fn beside(file: &str) -> String {
    format!("{file}.schema.tsv")
}

/// Reads a schema.
fn read_schema(path: &str) -> Result<Schema, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
    Schema::parse(&text).map_err(|e| format!("{path}: {e}"))
}

/// The schema to name fields by: `given`, else the first of `candidates` that exists, else — with the machine's
/// `run` arguments — the one the Rust machine writes for the first of `snapshots` it restores. A schema file that does
/// not read is a refusal; a machine that writes none for either snapshot is said on stderr, and the fields go unnamed
/// (the differences by offset, as without a schema).
fn find_schema(
    con: &mut Console,
    given: Option<&String>,
    candidates: &[String],
    snapshots: &[&str],
    run: &[OsString],
) -> Result<Option<(String, Schema)>, String> {
    if let Some(p) = given {
        return read_schema(p).map(|s| Some((p.clone(), s)));
    }
    for c in candidates {
        if Path::new(c).is_file() {
            return read_schema(c).map(|s| Some((c.clone(), s)));
        }
    }
    if run.is_empty() {
        return Ok(None);
    }
    let mut why = Vec::new();
    for snap in snapshots {
        match write_schema(snap, run) {
            Ok(s) => return Ok(Some((format!("the Rust machine's schema of {snap}"), s))),
            Err(e) => why.push(e),
        }
    }
    con.line(
        To::Err,
        &format!("ngfxe snapshot: no schema, the fields unnamed: {}", why.join("; ")),
    );
    Ok(None)
}

/// `ngfxe run ARGS`' options, its front end's flags and its DSP request, boxed in a frame of their own: the schema
/// writer's frame holds the box (the stack-size lint's 16 KiB, which the options' copies would pass).
#[inline(never)]
fn parse_run(
    run: &[OsString],
) -> Result<
    Box<(
        SessionOptions,
        crate::run::front::Front,
        ngfxe_emu_session::dsp::DspRequest,
    )>,
    String,
> {
    let args = run.iter().skip_while(|a| a.as_os_str() == "run");
    let argv = std::iter::once(OsString::from("ngfxe run")).chain(args.cloned());
    ngfxe_args::native::parse_run_edge::<crate::run::front::Front>(argv)
        .map(Box::new)
        .map_err(|e| match e {
            ngfxe_args::native::NativeError::Clap(c) => c.render().to_string().trim_end().to_owned(),
            other => other.to_string(),
        })
}

/// The machine `ngfxe run ARGS` builds, restored from `file` with nothing run and nothing written (the zero-step
/// restore), saved again by the schema writer: the schema, once the re-save is `file` byte for byte
/// and its rows tile it.
fn write_schema(file: &str, run: &[OsString]) -> Result<Schema, String> {
    let bytes = read(file)?;
    let snap = frame(&bytes, file)?;
    let parsed = parse_run(run)?;
    let (mut o, front, dsp) = *parsed;
    zero_step(&mut o, file);
    // nothing runs: no compiler thread to place
    let mut ins = crate::run::open::inputs(
        &o,
        !front.no_landmarks,
        NativeTime::new().unix_seconds(),
        ngfxe_host::placement::Policy::OFF,
    );
    // the DSP `ngfxe run ARGS` would resolve: the build's default where ARGS name none
    crate::run::open::dsp_at_the_edge(&mut o, &mut ins, &dsp)?;
    let mut s = Session::open(o, ins).map_err(|e| {
        let mut lines: Vec<String> = e.printed.iter().map(|l| l.text.clone()).collect();
        lines.extend(e.lines.iter().cloned());
        format!("the machine refused {file}: {}", lines.join(" / "))
    })?;
    let (again, sch) = s.schema()?;
    if again != bytes {
        let at = again
            .iter()
            .zip(&bytes)
            .position(|(x, y)| x != y)
            .unwrap_or_else(|| again.len().min(bytes.len()));
        return Err(format!(
            "{file}: restored and saved again, the machine writes another file (byte {at} differs; {} bytes, the \
             snapshot {}): a schema of it would not describe the snapshot",
            again.len(),
            bytes.len()
        ));
    }
    let bad = schema::check(&snap, &sch, 8);
    if !bad.is_empty() {
        return Err(format!("{file}: the schema does not tile it: {}", bad.join("; ")));
    }
    Ok(sch)
}

/// `o` as the zero-step restore of `file`: restored, run for no step, writing nothing (no snapshot, trace, screenshot,
/// sound, die or host link) — the options that shape the machine, and with them its identity, as given.
fn zero_step(o: &mut SessionOptions, file: &str) {
    o.snapshots.restore = Some(file.into());
    o.snapshots.at.clear();
    o.snapshots.out = None;
    o.snapshots.rewind = None;
    o.run.steps = 0;
    o.media.nor_out = None;
    o.instruments.trace = None;
    o.instruments.lstrace = None;
    o.links.fbus_tcp = None;
    o.links.ir_tcp = None;
    o.outputs.screenshot = None;
    o.outputs.shot_every = 0;
    o.outputs.audio_out = None;
    o.outputs.quiet = true;
}

fn schema_cmd(con: &mut Console, file: &str, out: Option<&String>, run: &[OsString]) -> Result<u8, String> {
    let sch = write_schema(file, run)?;
    let text = sch.to_tsv();
    let dest = out.cloned().unwrap_or_else(|| beside(file));
    if dest == "-" {
        con.text(To::Out, &text);
        return Ok(exit::OK);
    }
    files::write(&dest, text.as_bytes()).map_err(|_| format!("cannot write {dest}"))?;
    let (secs, rows) = (sch.sections().count(), sch.rows().len());
    con.line(To::Out, &format!("{file}: {secs} section(s), {rows} row(s) -> {dest}"));
    Ok(exit::OK)
}

fn read(path: &str) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))
}

fn frame<'a>(bytes: &'a [u8], path: &str) -> Result<d4sn::File<'a>, String> {
    d4sn::File::parse(bytes, path).map_err(|e| e.why)
}

/// The die `file` was taken on among those its phone instance's folder keeps, as the apps find it (a replay's copy, or
/// the image kept for its snapshots, packed beside its name, or as it is by an earlier version:
/// `files::read_or_packed`), and where it lies.
fn started_on(file: &Path, bytes: &[u8]) -> Result<(PathBuf, Vec<u8>), String> {
    let at = std::path::absolute(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let phone = at.parent().and_then(Path::parent).unwrap_or(&at);
    let replays = phone.join(REPLAYS_DIR);
    let numbers = std::fs::read_dir(&replays).into_iter().flatten().flatten();
    let numbers = launch::replay_numbers(numbers.map(|e| e.file_name().to_string_lossy().into_owned()));
    let start = |n: u64| replays.join(n.to_string()).join(START_DIE);
    snapshot::die_of(bytes.get(..snapshot::HEAD).unwrap_or(bytes))
        .and_then(|die| {
            // the flash image kept for the folder's snapshots, once the library's own gave way to another
            let image = replays.join(startdie::KEPT_IMAGES).join(startdie::kept_image_name(die));
            let kept = startdie::candidates(numbers, start, image, phone.join(MEDIA_DIR).join(NOR_FILE));
            startdie::find(kept, die, |c| files::read_or_packed(&c.to_string_lossy(), None).ok())
        })
        .ok_or_else(|| {
            format!(
                "{}: the flash image it was taken on is not beside it: name it with --flash",
                file.display()
            )
        })
}

fn media(con: &mut Console, file: &Path, out: &Path, flash: Option<&PathBuf>) -> Result<u8, String> {
    if files::inside_git_tree(out) {
        return Err(format!(
            "refusing to write {}: it is inside a git work tree (a phone's memory is Nokia's, or a person's own)",
            out.display()
        ));
    }
    let name = file.display().to_string();
    let bytes = read(&name)?;
    frame(&bytes, &name)?;
    let (start, laid) = match flash {
        Some(p) => (p.clone(), read(&p.display().to_string())?),
        None => started_on(file, &bytes)?,
    };
    let mut beside = |slot: &str| {
        let own = slot.rsplit_once('.').map_or(slot, |(_, own)| own);
        let at = ngfxe_emu_session::open::media::beside(&start.to_string_lossy(), own);
        files::read_or_packed(&at, None).ok()
    };
    let media = snapshot::media(&bytes, &laid, &mut beside).map_err(|e| format!("{name}: {e}"))?;
    std::fs::create_dir_all(out).map_err(|e| format!("cannot make {}: {e}", out.display()))?;
    for m in media {
        let to = out.join(&m.slot);
        let at = disk::write_new(&to, &m.bytes, None).map_err(|e| format!("cannot write {}: {e}", to.display()))?;
        con.line(
            To::Out,
            &format!("{}, {} bytes: {}", m.slot, m.bytes.len(), at.display()),
        );
    }
    Ok(exit::OK)
}

/// The command.
pub(crate) fn main(cmd: &Cmd, con: &mut Console) -> u8 {
    let r = match cmd {
        Cmd::Info { file, json } => info(con, file, *json),
        Cmd::Sections {
            file,
            only,
            schema,
            json,
            run,
        } => sections(con, file, only, schema.as_ref(), *json, run),
        Cmd::Diff {
            a,
            b,
            fields,
            schema,
            json,
            run,
        } => diff(con, (a, b), *fields, schema.as_ref(), *json, run),
        Cmd::Media { file, out, flash } => media(con, file, out, flash.as_ref()),
        Cmd::Schema { file, out, run } => schema_cmd(con, file, out.as_ref(), run),
    };
    r.unwrap_or_else(|why| refuse(con, &why))
}

fn ids(f: &d4sn::File<'_>) -> Value {
    let i = &f.info.id;
    json!({
        "machine_config": format!("{:016X}", i.machine_config),
        "firmware": format!("{:016X}", i.firmware),
        "options": format!("{:016X}", i.options),
        "die": format!("{:016X}", i.die),
    })
}

fn info(con: &mut Console, file: &str, as_json: bool) -> Result<u8, String> {
    let bytes = read(file)?;
    let f = frame(&bytes, file)?;
    let i = &f.info;
    let schema = Path::new(&beside(file)).is_file().then(|| beside(file));
    // the file's own: 2 (the format of record), 3, or 4 (a machine of more than one medium)
    let version = d4sn::version_of(&bytes).unwrap_or(d4sn::VERSION_2);
    if as_json {
        crate::json::line(
            con,
            &json!({
                "file": file, "bytes": bytes.len(), "version": version,
                "steps": i.steps, "tick": i.tick, "payload": i.payload_len, "ids": ids(&f),
                "sections": f.sections.len(), "schema": schema,
            }),
        );
        return Ok(exit::OK);
    }
    con.line(
        To::Out,
        &format!("{file}: D4SN version {version}, {} byte(s)", bytes.len()),
    );
    con.line(To::Out, &format!("  steps {}  tick {}", i.steps, i.tick));
    con.line(
        To::Out,
        &format!(
            "  machine 0x{:016X}  firmware 0x{:016X}  options 0x{:016X}  die 0x{:016X}",
            i.id.machine_config, i.id.firmware, i.id.options, i.id.die
        ),
    );
    con.line(
        To::Out,
        &format!("  {} section(s), {} payload byte(s)", f.sections.len(), i.payload_len),
    );
    if let Some(s) = schema {
        con.line(To::Out, &format!("  schema {s}"));
    }
    Ok(exit::OK)
}

fn sections(
    con: &mut Console,
    file: &str,
    only: &[String],
    schema: Option<&String>,
    as_json: bool,
    run: &[OsString],
) -> Result<u8, String> {
    let bytes = read(file)?;
    let f = frame(&bytes, file)?;
    let named = find_schema(con, schema, &[beside(file)], &[file], run)?;
    for want in only {
        if f.section(want).is_none() {
            return Err(format!("{file} has no section {want}"));
        }
    }
    let mut out = Vec::new();
    for sec in &f.sections {
        if !only.is_empty() && !only.contains(&sec.name) {
            continue;
        }
        let payload = f.payload(sec);
        let rows: Vec<(u64, u64, String, String)> = match &named {
            Some((_, s)) => s
                .saved_rows(&sec.name)
                .map(|r| {
                    (
                        r.offset,
                        r.length,
                        r.describe(),
                        schema::value(payload, r, r.offset).to_string(),
                    )
                })
                .collect(),
            None => Vec::new(),
        };
        if as_json {
            out.push(json!({
                "name": sec.name, "version": sec.version, "length": sec.length, "start": sec.start,
                "fields": rows.iter().map(|(o, l, d, v)| json!({"offset": o, "length": l, "field": d, "value": v}))
                    .collect::<Vec<_>>(),
            }));
            continue;
        }
        con.line(
            To::Out,
            &format!(
                "{:<24} v{:<3} {:>9} byte(s) at {}",
                sec.name, sec.version, sec.length, sec.start
            ),
        );
        for (o, l, d, v) in &rows {
            con.line(To::Out, &format!("  +{o:<7} {l:>6}  {d} = {v}"));
        }
    }
    if as_json {
        crate::json::line(
            con,
            &json!({"file": file, "schema": named.as_ref().map(|n| &n.0), "sections": out}),
        );
    } else if let Some((p, _)) = &named {
        con.line(To::Out, &format!("(fields by {p})"));
    }
    Ok(exit::OK)
}

fn difference(d: &Difference) -> Value {
    json!({"section": d.section(), "text": d.to_string()})
}

fn diff(
    con: &mut Console,
    (a, b): (&str, &str),
    fields: usize,
    schema: Option<&String>,
    as_json: bool,
    run: &[OsString],
) -> Result<u8, String> {
    let (ba, bb) = (read(a)?, read(b)?);
    let (fa, fb) = (frame(&ba, a)?, frame(&bb, b)?);
    let named = if ba == bb {
        None
    } else {
        find_schema(con, schema, &[beside(a), beside(b)], &[a, b], run)?
    };
    let ds = if ba == bb {
        Vec::new()
    } else {
        diff::files(
            &fa,
            &fb,
            named.as_ref().map(|n| &n.1),
            &DiffOptions { fields, header: true },
        )
    };
    let differing = diff::sections_differing(&ds);
    if as_json {
        crate::json::line(
            con,
            &json!({
                "a": a, "b": b, "equal": ds.is_empty(), "schema": named.as_ref().map(|n| &n.0),
                "sections_differing": differing, "differences": ds.iter().map(difference).collect::<Vec<_>>(),
            }),
        );
    } else {
        for d in &ds {
            con.line(To::Out, &format!("  {d}"));
        }
        if ds.is_empty() {
            con.line(To::Out, "the snapshots are the same");
        } else {
            con.line(
                To::Out,
                &format!(
                    "{differing} section(s) differ{}",
                    match &named {
                        Some((p, _)) => format!(" (fields by {p})"),
                        None => String::from(" (no schema: offsets only)"),
                    }
                ),
            );
        }
    }
    Ok(if ds.is_empty() { exit::OK } else { exit::FAILURE })
}
