// SPDX-License-Identifier: MPL-2.0

//! `ngfxe identify IMAGE`: the image's identity and entry, with no machine (`ngfxe_emu_session::open::entry_only`: the
//! run's staging, and the identity and entry rule of the image's platform — a DCT-4 image's reset branch, a TIKU
//! image's header): its stdout lines in their recorded format, its refusals under `ngfxe`'s name.
//! `--json` adds the platform the image was read as (`dct4`, `dct4-tiku`) and the machine the identity resolves to (the
//! catalogue's resolver, `--board` as `ngfxe run` takes it): its board, the registered build the image is, and its DSP
//! slots — each by its path (`upp.dsp`), with what it runs when `--dsp` is left out, what it can run in this build of
//! ngfxe and its program's identity.

use ngfxe_catalogue::FirmwareIdentity;
use ngfxe_emu_proto::api::BlobKind;
use ngfxe_emu_proto::payload::ExitKind;
use ngfxe_emu_session::open::entry_only;
use ngfxe_host::console::{Console, To};
use ngfxe_hostlink::frontend::inputs::file;
use serde_json::{Value, json};

use crate::run::open::STAGE_MAX;

/// `ngfxe identify`'s arguments.
#[derive(clap::Args, Debug)]
pub(crate) struct Args {
    /// The image: a decrypted MCU image or a whole flash image
    #[arg(value_name = "IMAGE")]
    image: String,
    /// Print the refusals only (no firmware line)
    #[arg(long)]
    quiet: bool,
    /// The board to resolve the machine for (--json; default: the image's pairing)
    #[arg(long, value_name = "ID")]
    board: Option<String>,
    /// The answer as one JSON object: the identity, the entry, the machine it resolves to
    #[arg(long)]
    json: bool,
}

/// A refusal line of the session's, under `ngfxe identify`'s name.
fn renamed(line: &str) -> String {
    match line.strip_prefix("ngfxe: ") {
        Some(rest) => format!("ngfxe identify: {rest}"),
        None => line.to_owned(),
    }
}

/// The command.
pub(crate) fn main(a: &Args, con: &mut Console) -> u8 {
    let r = entry_only(&a.image, &file(BlobKind::Image, &a.image, Some(STAGE_MAX)), a.quiet);
    let code = crate::code_of(r.exit);
    if !a.json {
        for l in &r.stdout {
            con.line(To::Out, l);
        }
        for l in &r.stderr {
            con.line(To::Err, &renamed(l));
        }
        return code;
    }
    let identity = r
        .identity
        .as_ref()
        .map(|id| json!({"product": id.product, "version": id.version, "date": id.date, "block": id.va}));
    let machine = if r.exit == ExitKind::Ok || r.exit == ExitKind::Undecodable {
        let fi = FirmwareIdentity {
            product: r.identity.as_ref().map(|id| id.product.as_str()),
            version: r.identity.as_ref().map(|id| id.version.as_str()),
            product_type: None,
            key: None,
        };
        match ngfxe_catalogue::resolve(&fi, a.board.as_deref()) {
            Ok(m) => json!({
                "board": m.board.id,
                "title": m.board.title,
                "product": m.product.map(|p| p.designator),
                "build": m.build.map(|b| b.id),
                "machine_config": m.machine_config_id(),
                "machine_config_hash": format!("{:016X}", m.machine_config_hash()),
                "paired": m.paired,
                "board_given": m.board_given,
                "dsp": ngfxe_emu_session::dsp::slots(&m)
                    .iter()
                    .map(|s| {
                        json!({
                            "slot": s.path,
                            "default": s.default.name(),
                            "offered": s.offered.iter().map(|i| i.name()).collect::<Vec<_>>(),
                            "program": s.program.map(|c| c.to_string()),
                        })
                    })
                    .collect::<Vec<_>>(),
            }),
            Err(e) => json!({"refused": e.why, "code": e.kind.code()}),
        }
    } else {
        Value::Null
    };
    let v = json!({
        "image": a.image,
        "platform": r.platform.name(),
        "identity": identity,
        "entry": r.entry,
        "word": r.word,
        "branch_at": r.branch_at,
        "machine": machine,
        "stdout": r.stdout,
        "stderr": r.stderr.iter().map(|l| renamed(l)).collect::<Vec<_>>(),
        "exit": code,
    });
    crate::json::line(con, &v);
    code
}
