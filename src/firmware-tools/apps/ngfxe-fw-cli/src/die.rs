// SPDX-License-Identifier: MPL-2.0

//! `die assemble|lay|unscramble`: the static die from a package's containers (with the die checks), and the laid die
//! as `ngfxe run --firmware|--flash [--pmm] [--ppm] --steps 0 --nor-out` lays it, with the run's lines and refusals. A
//! content image (`--content`) is laid at its own address, as the factory's procedure `dct4-image` lays it. With a
//! content image or the language pack's container, the layout comes from the containers (`DieLayout::with_areas`), as
//! the factory lays: the window is the pack container's erase area, so a store laid right above it stays (an 8 MiB
//! die's). `unscramble` makes the flash image of a phone's NOR read off the chip (`ngfxe_fw_facade::nor`): the MCU
//! decrypted as the factory decrypts an installer's records, every other byte as read.

use std::path::PathBuf;

use clap::{Args, Subcommand};
use ngfxe_fw_core::{KeyState, Limits, Verdict};
use ngfxe_fw_facade::decrypt::{DecryptOpts, decrypt_file};
use ngfxe_fw_facade::die::{
    ContainerAreas, DieCheck, DieLayout, DieSize, DieSpec, McuInput, Nor, Placed, Spec, UnitData, WindowInput,
    WindowMode, nor_out_line,
};
use ngfxe_fw_facade::phoenix::FlashFile;
use ngfxe_fw_proto::identify::IdentityFacts;
use serde_json::{Value, json};

use crate::io;
use crate::{Ctx, exit, exit_of};

/// `die`'s commands.
#[derive(Subcommand, Debug)]
pub(crate) enum DieCmd {
    /// Assemble the static die: the MCU container decrypted and placed at its runs, a window at its base, a PMM
    Assemble(AssembleArgs),
    /// Lay a die as `ngfxe run` does before the machine starts: --firmware or --flash, with --ppm, --content and --pmm
    Lay(LayArgs),
    /// Make the flash image of a phone's NOR read off the chip, its MCU in the stored form: the MCU decrypted, every
    /// other byte as read
    Unscramble(UnscrambleArgs),
}

/// `die unscramble`'s arguments.
#[derive(Args, Debug)]
pub(crate) struct UnscrambleArgs {
    /// The NOR as read: the whole chip from 0x01000000 (a host path or a VFS path)
    #[arg(value_name = "NOR")]
    input: String,
    /// The flash image to write
    #[arg(short, long, value_name = "NOR")]
    out: PathBuf,
    /// Replace an existing output
    #[arg(long)]
    replace: bool,
}

/// `die assemble`'s arguments.
#[derive(Args, Debug)]
pub(crate) struct AssembleArgs {
    /// The MCU's Phoenix container (a host path or a VFS path into an installer)
    #[arg(long, value_name = "FLS")]
    mcu: String,
    /// The language pack's container: the die the emulator boots
    #[arg(long, value_name = "FLS", conflicts_with = "ucp")]
    ppm: Option<String>,
    /// Or the content package's container (the die the factory boots to extract the content)
    #[arg(long, value_name = "FLS")]
    ucp: Option<String>,
    /// A .pm whose records the PMM holds (unit data: into the die only)
    #[arg(long, value_name = "FILE", conflicts_with = "virgin")]
    pm: Option<PathBuf>,
    /// A virgin PMM
    #[arg(long)]
    virgin: bool,
    /// The SW-type record (4/15) with --pm or --virgin: `auto` or a text
    #[arg(long, value_name = "auto|TEXT")]
    sw_type: Option<String>,
    /// The die's size in bytes (default: from the image's PMM page table, `size`)
    #[arg(long, value_name = "BYTES")]
    size: Option<u32>,
    /// The die to write
    #[arg(short, long, value_name = "NOR")]
    out: PathBuf,
    /// Replace an existing output
    #[arg(long)]
    replace: bool,
}

/// `die lay`'s arguments.
#[derive(Args, Debug)]
pub(crate) struct LayArgs {
    /// A decrypted MCU image laid at the flash base
    #[arg(
        long,
        value_name = "IMG",
        conflicts_with = "flash",
        required_unless_present = "flash"
    )]
    firmware: Option<String>,
    /// A whole die, exactly the NOR's size
    #[arg(long, value_name = "DIE")]
    flash: Option<String>,
    /// A window image (PPM or UCP), or its Phoenix container, laid at the image's window (header +0x8C on the die,
    /// else 0x01800000) after the window is erased: a container's erase area, else 2 MiB
    #[arg(long, value_name = "WIN")]
    ppm: Option<String>,
    /// A content image's Phoenix container (newer packages), laid at its own address after its area is erased
    #[arg(long, value_name = "FLS")]
    content: Option<String>,
    /// A flat PMM laid at --pmm-base
    #[arg(long, value_name = "FLAT")]
    pmm: Option<String>,
    /// Where --pmm is laid (default 0x01A00000)
    #[arg(long, value_name = "ADDR", value_parser = parse_u32)]
    pmm_base: Option<u32>,
    /// The NOR's size in bytes (default 16 MiB)
    #[arg(long, value_name = "BYTES", value_parser = parse_u32)]
    nor_size: Option<u32>,
    /// The die to write
    #[arg(short, long, value_name = "NOR")]
    out: PathBuf,
    /// Replace an existing output
    #[arg(long)]
    replace: bool,
}

/// A number in decimal or `0x` hex.
fn parse_u32(s: &str) -> Result<u32, String> {
    let r = match s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        Some(h) => u32::from_str_radix(h, 16),
        None => s.parse(),
    };
    r.map_err(|_| format!("{s}: not a 32-bit number"))
}

/// `die …`.
pub(crate) fn main(cx: &mut Ctx<'_>, cmd: &DieCmd) -> u8 {
    match cmd {
        DieCmd::Assemble(a) => assemble(cx, a),
        DieCmd::Lay(a) => lay(cx, a),
        DieCmd::Unscramble(a) => unscramble(cx, a),
    }
}

fn check_json(c: &DieCheck) -> Value {
    json!({"id": c.id, "required": c.required, "verdict": c.verdict.name(), "detail": c.detail})
}

fn assemble(cx: &mut Ctx<'_>, a: &AssembleArgs) -> u8 {
    let Some((win_arg, mode)) = a
        .ppm
        .as_ref()
        .map(|p| (p, WindowMode::Ppm))
        .or_else(|| a.ucp.as_ref().map(|u| (u, WindowMode::Ucp)))
    else {
        return cx.fail(exit::USAGE, "die assemble needs --ppm or --ucp");
    };
    let limits = Limits::default();
    let mcu_c = match io::read_input(cx, &a.mcu).map(|b| FlashFile::parse(b, &limits)) {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return cx.fail(exit_of(&e), &format!("{}: {e}", a.mcu)),
        Err(code) => return code,
    };
    let dec = match decrypt_file(&mcu_c, &DecryptOpts::default()) {
        Ok(d) => d,
        Err(e) => return cx.fail(exit_of(&e), &format!("{}: refused: {e}", a.mcu)),
    };
    let win_c = match io::read_input(cx, win_arg).map(|b| FlashFile::parse(b, &limits)) {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return cx.fail(exit_of(&e), &format!("{win_arg}: {e}")),
        Err(code) => return code,
    };
    let (win_base, win_bytes) = match win_c.flash_cpu_bytes() {
        Ok(x) => x,
        Err(e) => return cx.fail(exit_of(&e), &format!("{win_arg}: {e}")),
    };
    let opts = ngfxe_fw_facade::pm::ImportOptions {
        sw_type: a.sw_type.as_ref().map(|t| {
            if t == "auto" {
                ngfxe_fw_facade::pm::SwType::Auto
            } else {
                ngfxe_fw_facade::pm::SwType::Text(t.clone())
            }
        }),
        ..ngfxe_fw_facade::pm::ImportOptions::default()
    };
    let pmm = if let Some(p) = &a.pm {
        let text = match io::read(p) {
            Ok(t) => t,
            Err(why) => return cx.fail(exit::REJECTED, &why),
        };
        Some(ngfxe_fw_facade::pm::import(
            &dec.plain,
            &ngfxe_fw_facade::pm::read(&text),
            &opts,
        ))
    } else if a.virgin {
        Some(ngfxe_fw_facade::pm::virgin(
            &dec.plain,
            &ngfxe_fw_facade::pm::VirginIdentity::default(),
            &opts,
        ))
    } else {
        None
    };
    let pmm = match pmm.transpose() {
        Ok(p) => p,
        Err(e) => return cx.fail(exit_of(&e), &format!("{e}")),
    };
    let runs = mcu_c.cpu_runs();
    let mcu_areas = mcu_c.erase_areas();
    let win_areas = win_c.erase_areas();
    let size = a.size.map_or(DieSize::Auto, DieSize::Explicit);
    let spec = DieSpec {
        base: Nor::DCT4.base,
        size,
        mcu: McuInput {
            plain: &dec.plain,
            runs: Some(&runs),
            erase_areas: Some(&mcu_areas),
        },
        window: Some(WindowInput {
            bytes: &win_bytes,
            base: win_base,
            erase_areas: Some(&win_areas),
            mode,
        }),
        pmm: pmm.as_ref(),
        unit: UnitData::default(),
        blobs: &[],
    };
    let die = match ngfxe_fw_facade::die::assemble(&spec) {
        Ok(d) => d,
        Err(r) => {
            if cx.json {
                cx.doc(&json!({"schema": "ngfxe.fw.die-build/1", "error": r.to_string(),
                               "checks": r.checks.iter().map(check_json).collect::<Vec<_>>()}));
            }
            return cx.fail(exit::FAILURE, &r.to_string());
        }
    };
    if let Err(why) = io::write_file(&a.out, &die.image, a.replace, cx.allow_git_tree) {
        return cx.fail(exit::FAILURE, &why);
    }
    let failed = die.checks.iter().filter(|c| c.verdict == Verdict::Fail).count();
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.die-build/1",
            "out": a.out.display().to_string(),
            "summary": {"size": die.image.len(), "size_basis": die.size_basis.name(),
                        "checks_failed": failed, "sha256": ngfxe_digest::Hex(&die.sha256).to_string()},
            "checks": die.checks.iter().map(check_json).collect::<Vec<_>>(),
        }));
    } else {
        cx.line(&format!(
            "die  {}  {} B  sha256 {}  (size from {})",
            a.out.display(),
            die.image.len(),
            ngfxe_digest::Hex(&die.sha256),
            die.size_basis.name()
        ));
        for c in &die.checks {
            cx.line(&format!("  {}  {}  {}", c.id, c.verdict.name(), c.detail));
        }
    }
    exit::OK
}

fn lay(cx: &mut Ctx<'_>, a: &LayArgs) -> u8 {
    let (name, image, flash) = match (&a.firmware, &a.flash) {
        (Some(f), None) => (f.as_str(), io::read_input(cx, f), false),
        (None, Some(f)) => (f.as_str(), io::read_input(cx, f), true),
        _ => return cx.fail(exit::USAGE, "give one of --firmware and --flash"),
    };
    let image = match image {
        Ok(b) => b,
        Err(code) => return code,
    };
    let limits = Limits::default();
    // a window image, or its Phoenix container flattened (as the factory takes its windows)
    let ppm = match a
        .ppm
        .as_ref()
        .map(|p| io::read_input(cx, p).map(|b| (p, b)))
        .transpose()
    {
        Ok(Some((p, b))) => match ngfxe_fw_facade::window::window(b, &limits) {
            Ok(w) => Some(w),
            Err(e) => return cx.fail(exit_of(&e), &format!("{p}: {e}")),
        },
        Ok(None) => None,
        Err(code) => return code,
    };
    // a content image's container flattened: its CPU base, its bytes, its erase areas
    let content = match a
        .content
        .as_ref()
        .map(|p| io::read_input(cx, p).map(|b| (p, b)))
        .transpose()
    {
        Ok(Some((p, b))) => {
            let flat = FlashFile::parse(b, &limits).and_then(|c| c.flash_cpu_bytes().map(|f| (f, c.erase_areas())));
            match flat {
                Ok(((base, bytes), areas)) => Some((base, bytes, areas)),
                Err(e) => return cx.fail(exit_of(&e), &format!("{p}: {e}")),
            }
        }
        Ok(None) => None,
        Err(code) => return code,
    };
    let pmm = match a.pmm.as_ref().map(|p| io::read_input(cx, p)).transpose() {
        Ok(p) => p,
        Err(code) => return code,
    };
    let mut spec = if flash {
        Spec::flash(name, &image)
    } else {
        Spec::firmware(name, &image)
    };
    if let (Some(p), Some(b)) = (&a.pmm, &pmm) {
        spec = spec.with_pmm(p, b);
    }
    if let Some(base) = a.pmm_base {
        spec = spec.with_pmm_base(base);
    }
    if let (Some(p), Some(w)) = (&a.ppm, &ppm) {
        spec = spec.with_ppm(p, &w.bytes);
    }
    let nor = Nor {
        size: a.nor_size.unwrap_or(Nor::DCT4.size),
        ..Nor::DCT4
    };
    if let (Some(p), Some((base, bytes, _))) = (&a.content, &content) {
        spec = spec.with_content(p, bytes, *base);
    }
    // with the language pack's container or a content image, the layout the containers give, as the factory lays by:
    // the window's area (its container's erase area), the content image's
    let pack_container = ppm.as_ref().is_some_and(|w| w.base.is_some());
    if pack_container || content.is_some() {
        let areas = ContainerAreas {
            mcu: &[],
            window: ppm
                .as_ref()
                .and_then(|w| w.base.map(|b| placed(b, w.bytes.len(), &w.erase_areas))),
            content: content.as_ref().map(|(b, bytes, areas)| placed(*b, bytes.len(), areas)),
        };
        match DieLayout::of_image(&image, nor).with_areas(&areas) {
            Ok(l) => spec = spec.with_layout(l),
            Err(e) => return cx.fail(exit::REJECTED, &format!("the layout: {e}")),
        }
    }
    let laid = match ngfxe_fw_facade::die::lay("(given)", nor, &spec) {
        Ok(l) => l,
        Err(r) => {
            for l in &r.printed {
                cx.line(l);
            }
            // an internal failure, else an input that does not open or fit
            let code = if r.refusal.is_internal() {
                exit::FAILURE
            } else {
                exit::USAGE
            };
            return cx.fail(code, &r.to_string());
        }
    };
    if let Err(why) = io::write_file(&a.out, &laid.die, a.replace, cx.allow_git_tree) {
        return cx.fail(exit::FAILURE, &why);
    }
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.die-lay/1",
            "out": a.out.display().to_string(),
            "size": laid.die.len(),
            "sha256": ngfxe_digest::sha256_hex(&laid.die).to_string(),
            "mcu_bytes": laid.mcu_bytes,
            "pmm": laid.pmm.as_ref().map(|p| json!({"base": format!("0x{:08X}", p.base), "len": p.len})),
            "ppm": laid.ppm.as_ref().map(|p| json!({"base": format!("0x{:08X}", laid.layout.window.base), "len": p.len})),
            "content": laid.content.as_ref().map(|c| json!({"base": format!("0x{:08X}", c.base), "len": c.len})),
            "lines": laid.lines,
        }));
    } else {
        for l in &laid.lines {
            cx.line(l);
        }
        cx.line(&nor_out_line(&a.out.display().to_string(), laid.die.len()));
    }
    exit::OK
}

fn unscramble(cx: &mut Ctx<'_>, a: &UnscrambleArgs) -> u8 {
    let nor = match io::read_input(cx, &a.input) {
        Ok(b) => b,
        Err(code) => return code,
    };
    let u = match ngfxe_fw_facade::nor::unscramble(&nor) {
        Ok(u) => u,
        Err(e) => return cx.fail(exit_of(&e), &format!("{}: refused: {e}", a.input)),
    };
    if let Err(why) = io::write_file(&a.out, &u.die, a.replace, cx.allow_git_tree) {
        return cx.fail(exit::FAILURE, &why);
    }
    let method = match &u.report.key {
        KeyState::Recovered(m) => m.id(),
        other => other.id(),
    };
    let facts = ngfxe_fw_facade::identify::mcu_facts(&u.die);
    let pack = ngfxe_fw_facade::identify::window_pack(&u.die);
    let identity = match &facts.identity {
        IdentityFacts::Found {
            va,
            version,
            date,
            product,
        } => format!("{product} {version} {date} (block {va})"),
        IdentityFacts::Error { error } => error.clone(),
    };
    let banner = pack.as_ref().map_or_else(String::new, |p| p.banner.join(" | "));
    let letter = pack.as_ref().and_then(|p| p.letter.clone());
    if cx.json {
        cx.doc(&json!({
            "schema": "ngfxe.fw.die-unscramble/1",
            "input": a.input,
            "out": a.out.display().to_string(),
            "size": u.die.len(),
            "sha256": ngfxe_digest::sha256_hex(&u.die).to_string(),
            "mcu_bytes": u.span,
            "key": {"method": method},
            "ladder": u.report.steps.iter().map(|s| json!({"check": s.oracle.name(), "verdict": s.verdict.name()}))
                .collect::<Vec<_>>(),
            "identity": facts.identity,
            "language_pack": {"letter": letter, "banner": pack.as_ref().map(|p| p.banner.clone())},
        }));
    } else {
        cx.line(&format!("  identity      {identity}"));
        cx.line(&format!(
            "  language pack {} · banner {banner}",
            letter.as_deref().unwrap_or("(no letter)")
        ));
        cx.line(&format!(
            "  MCU           {} B, decrypted from +0x84 · key <private> method {method} · {}",
            u.span,
            u.report
                .steps
                .iter()
                .map(|s| format!("{} {}", s.oracle.name(), s.verdict.name()))
                .collect::<Vec<_>>()
                .join(" · ")
        ));
        cx.line(&nor_out_line(&a.out.display().to_string(), u.die.len()));
    }
    exit::OK
}

/// A container laid at its CPU base, as the layout takes it.
fn placed(base: u32, len: usize, areas: &[(u32, u32)]) -> Placed<'_> {
    Placed {
        base,
        len: u32::try_from(len).unwrap_or(u32::MAX),
        areas,
    }
}
