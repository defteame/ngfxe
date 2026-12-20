// SPDX-License-Identifier: MPL-2.0

//! `mcu checksum|tables|landmarks|dsp|tiku-dsp|tiku-chip`: an MCU image's facts. The MCU checksum, the PM type
//! directory, the UEM driver's tables, the RW record and the landmark set are resolved here; the DSP image in [`dsp`],
//! a TIKU image's DSP programs and chip tables in [`tiku`].
//!
//! `mcu landmarks --json`'s `e1` carries `rw` and `sig` in the MCU facts' canonical text (`identify --json`'s `mcu.e1`
//! the rest), and `tests/cli.rs` holds them to the values recorded on the reference implementation.

mod dsp;
mod tiku;

use std::path::Path;

use clap::Subcommand;
use ngfxe_fw_core::vocab;
use ngfxe_fw_facade::identify::hex32;
use ngfxe_fw_mcu::checksum::{ChecksumVerdict, mcu_checksum};
use ngfxe_fw_mcu::sig::SigSet;
use ngfxe_fw_mcu::{DCT4_LINK_BASE, image_facts, scatter};
use serde_json::json;

use crate::io;
use crate::{Ctx, exit};

/// `mcu`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum McuCmd {
    /// The MCU checksum: the stored BE16 at +0x26 against the sum over [+0x100, the span's end]
    Checksum {
        /// Decrypted MCU images or dies
        #[arg(value_name = "IMG", required = true)]
        images: Vec<String>,
    },
    /// The PM type directory and the UEM driver's tables
    Tables {
        /// A decrypted MCU image or a die
        #[arg(value_name = "IMG")]
        image: String,
    },
    /// The DSP image: region, vectors and their classes, the reset handler's copy, fill and initialisation tables,
    /// IVPD/IVPH and main, read by walking the handler (addresses, lengths, counts and hashes only); a decrypted WD2
    /// core's program read through its DSP's window, with the block the MCU copies and every byte by what claims it
    Dsp {
        /// A decrypted MCU image, a die or a decrypted WD2 core
        #[arg(value_name = "IMG")]
        image: String,
        /// Also the Lead3 descent, the per-KiB coverage, the port, MMR and status-register census, the vectors' CTSI
        /// table and the MDI's call chains (a DCT-4 image's)
        #[arg(long)]
        census: bool,
    },
    /// A TIKU image's two DSP programs: where each lies, what the MCU hands each DSP, what each DSP's own loaders load
    /// (walked), the A-DSP's section table checked, every program byte by who claims it (addresses, lengths, counts)
    TikuDsp {
        /// A decrypted TIKU MCU image
        #[arg(value_name = "IMG")]
        image: String,
        /// Also the descent over the view the loaders leave, every byte classed and every dense run placed
        #[arg(long)]
        census: bool,
    },
    /// A TIKU image's own chip tables as a chip-table draft: the blocks with their extents (joined with the linker's
    /// region table), the interrupt banks and sources, the hardware timers with their clocks, the early pad settings,
    /// the pins, the power chip's slots and the flash parts
    TikuChip {
        /// A decrypted TIKU MCU image
        #[arg(value_name = "IMG")]
        image: String,
    },
    /// The RW scatter record and the landmark set resolved over the MCU span
    Landmarks {
        /// A decrypted MCU image or a die
        #[arg(value_name = "IMG")]
        image: String,
        /// A landmark set file (`ngfxe.signatures/1`); default: the built-in DCT-4 set
        #[arg(long, value_name = "FILE")]
        signatures: Option<std::path::PathBuf>,
    },
}

/// `mcu …`.
pub(crate) fn main(cx: &mut Ctx<'_>, cmd: &McuCmd) -> u8 {
    match cmd {
        McuCmd::Checksum { images } => checksum(cx, images),
        McuCmd::Tables { image } => tables(cx, image),
        McuCmd::Landmarks { image, signatures } => landmarks(cx, image, signatures.as_deref()),
        McuCmd::Dsp { image, census } => dsp::dsp(cx, image, *census),
        McuCmd::TikuDsp { image, census } => tiku::tiku_dsp(cx, image, *census),
        McuCmd::TikuChip { image } => tiku::tiku_chip(cx, image),
    }
}

fn checksum(cx: &mut Ctx<'_>, images: &[String]) -> u8 {
    let mut rows = Vec::new();
    let mut code = exit::OK;
    for img in images {
        let b = match io::read_input(cx, img) {
            Ok(b) => b,
            Err(e) => {
                code = if images.len() == 1 { e } else { exit::PARTIAL };
                continue;
            }
        };
        match mcu_checksum(&b, DCT4_LINK_BASE) {
            Ok(k) => {
                if k.verdict == ChecksumVerdict::Mismatch {
                    code = exit::FAILURE;
                }
                if !cx.json {
                    cx.line(&format!(
                        "{img}  stored 0x{:04X}  computed 0x{:04X}  [0x{:X}, 0x{:X}]  {}",
                        k.stored,
                        k.computed,
                        k.range.0,
                        k.range.1,
                        k.verdict.name()
                    ));
                }
                rows.push(json!({"image": img, "stored": format!("0x{:04X}", k.stored),
                                 "computed": format!("0x{:04X}", k.computed),
                                 "range": [hex32(k.range.0), hex32(k.range.1)],
                                 "verdict": k.verdict.name()}));
            }
            Err(e) => {
                code = if images.len() == 1 {
                    exit::REJECTED
                } else {
                    exit::PARTIAL
                };
                if !cx.json {
                    cx.eline(&format!("ngfxe-fw: {img}: {e}"));
                }
                rows.push(json!({"image": img, "error": e.to_string()}));
            }
        }
    }
    if cx.json {
        cx.doc(&json!({"schema": "ngfxe.fw.mcu-checksum/1", "records": rows}));
    }
    code
}

fn tables(cx: &mut Ctx<'_>, image: &str) -> u8 {
    let b = match io::read_input(cx, image) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let f = image_facts(&b);
    let mcu = f.mcu(&b);
    let dir = ngfxe_fw_mcu::pmdir::locate(mcu);
    let uem_set = SigSet::from_def(&ngfxe_fw_mcu::sig::DCT4_UEM);
    let uem = uem_set.as_ref().ok().map(|s| ngfxe_fw_mcu::uem::locate(mcu, s));
    let uem_json = match &uem {
        Some(Ok(t)) => json!({"layout": t.layout.name(), "bits_va": hex32(t.bits_va),
                              "bound": t.bound, "rows": t.bits.len(), "boot_va": hex32(t.boot_va),
                              "boot": t.boot.len()}),
        Some(Err(e)) => json!({"error": e.to_string()}),
        None => json!({"error": "the built-in UEM landmark set does not load"}),
    };
    let dir_json = dir.as_ref().map(|d| {
        json!({"ids_at": format!("0x{:X}", d.ids_at), "descriptors_at": format!("0x{:X}", d.descriptors_at),
               "types": d.entries.iter().map(|t| json!({"id": t.id, "quota": t.quota, "count_a": t.count_a,
                   "count_b": t.count_b, "category": t.category})).collect::<Vec<_>>()})
    });
    if cx.json {
        cx.doc(&json!({"schema": "ngfxe.fw.mcu-tables/1", "image": image, "pm_directory": dir_json, "uem": uem_json}));
    } else {
        match &dir {
            Some(d) => {
                cx.line(&format!(
                    "PM type directory: {} types (ids at 0x{:X}, descriptors at 0x{:X})",
                    d.entries.len(),
                    d.ids_at,
                    d.descriptors_at
                ));
                cx.line("  id    quota  count_a count_b cat");
                for t in &d.entries {
                    cx.line(&format!(
                        "  {:<5} {:<6} {:<7} {:<7} {}",
                        t.id, t.quota, t.count_a, t.count_b, t.category
                    ));
                }
            }
            None => cx.line("PM type directory: none found"),
        }
        match &uem {
            Some(Ok(t)) => cx.line(&format!(
                "UEM tables: {} rows at {} ({} rows{}), power-on table at {} ({} entries)",
                t.layout.name(),
                hex32(t.bits_va),
                t.bits.len(),
                t.bound.map_or_else(String::new, |b| format!(", bound {b}")),
                hex32(t.boot_va),
                t.boot.len()
            )),
            Some(Err(e)) => cx.line(&format!("UEM tables: not located ({e})")),
            None => cx.line("UEM tables: the built-in landmark set does not load"),
        }
    }
    if dir.is_none() && !matches!(uem, Some(Ok(_))) {
        exit::REJECTED
    } else {
        exit::OK
    }
}

fn landmarks(cx: &mut Ctx<'_>, image: &str, signatures: Option<&Path>) -> u8 {
    let b = match io::read_input(cx, image) {
        Ok(b) => b,
        Err(e) => return e,
    };
    let set = match signatures {
        Some(p) => match std::fs::read_to_string(p) {
            Ok(t) => SigSet::parse(&t),
            Err(e) => return cx.fail(exit::REJECTED, &format!("--signatures {}: {e}", p.display())),
        },
        None => SigSet::from_def(&ngfxe_fw_mcu::sig::DCT4),
    };
    let set = match set {
        Ok(s) => s,
        Err(e) => return cx.fail(exit::REJECTED, &format!("the landmark set: {e}")),
    };
    let f = image_facts(&b);
    let mcu = f.mcu(&b);
    let count = scatter::scan(mcu, DCT4_LINK_BASE).map_or(0, |s| s.count);
    let rw = scatter::resolve(mcu, DCT4_LINK_BASE);
    let rw_text = match &rw {
        Ok(r) => format!(
            "OK|0x{:08X}|0x{:08X}|0x{:08X}|0x{:08X}|n={count}",
            r.va, r.src, r.dst, r.size
        ),
        Err(_) => format!("FORMAT|n={count}"),
    };
    let res = set.resolve_all(mcu);
    let sig = set.sigdump(&res, None);
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.mcu-landmarks/1",
            "image": image,
            "span": f.span.bytes,
            "rw": match &rw {
                Ok(r) => json!({"va": hex32(r.va), "src": hex32(r.src), "dst": hex32(r.dst), "size": hex32(r.size),
                                "candidates": count}),
                Err(e) => json!({"error": e.to_string(), "candidates": count}),
            },
            "sigdump": sig,
            "e1": {"rw": rw_text, "sig": sig},
        }));
    } else {
        match &rw {
            Ok(r) => cx.line(&format!(
                "RW record  at {}: {} -> {} + {} ({})",
                hex32(r.va),
                hex32(r.src),
                hex32(r.dst),
                hex32(r.size),
                vocab::count(count, "candidate")
            )),
            Err(e) => cx.line(&format!("RW record  none ({e}; {})", vocab::count(count, "candidate"))),
        }
        cx.line(&sig);
    }
    exit::OK
}
