// SPDX-License-Identifier: MPL-2.0

//! `--board list`: the whole catalogue read back as a run resolves it. "its default" marks the board a product's builds
//! get without `--board`, the first of its pairing.
//!
//! The memory line is read from the board's roles (every node's flash, RAM, NAND and serial EEPROM interfaces, whatever
//! its family); an unknown fact is printed in words. The four reference boards' lines are pinned byte for byte
//! (`tests/reference_list.rs`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

use ngfxe_desc::{
    Board, EepromPart, Fact, FactValue, Legality, MemPackage, NandKind, NandPart, Node, Part, PartRef, RamKind, Role,
};

use crate::catalogue::Catalogue;

/// Whether a role is a flash interface's.
const fn is_flash(r: &Role) -> bool {
    matches!(r, Role::Flash)
}

/// Whether a role is the external RAM interface's.
const fn is_ram(r: &Role) -> bool {
    matches!(r, Role::Ram)
}

/// Whether a role is a NAND interface's.
const fn is_nand(r: &Role) -> bool {
    matches!(r, Role::Nand)
}

/// Whether a role is a serial EEPROM's lines.
const fn is_eeprom(r: &Role) -> bool {
    matches!(r, Role::Eeprom)
}

/// The first part of `node` at a role `want` accepts that fits a memory package, with the package.
fn package_at(node: &Node, want: fn(&Role) -> bool) -> Option<(&'static Part, &'static MemPackage)> {
    node.roles().find_map(|(part, role)| {
        if !want(&role) {
            return None;
        }
        match part.fit.default_part() {
            Some(PartRef::Mem(m)) => Some((part, m)),
            _ => None,
        }
    })
}

/// One package holding both the NOR and the external RAM, which the list names after the memory.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct OnePackage {
    /// The package's reference designator (`D450`).
    pub refdes: &'static str,
    /// Its Nokia part code.
    pub code: u32,
    /// Its description.
    pub desc: &'static str,
    /// The vendor die it is, when known.
    pub die: Option<&'static str>,
}

/// The package a node's flash role and RAM role share, when they share one.
fn shared_package(node: &Node) -> Option<(&'static Part, &'static MemPackage)> {
    let (fp, np) = package_at(node, is_flash)?;
    let (rp, _) = package_at(node, is_ram)?;
    core::ptr::eq(fp, rp).then_some((fp, np))
}

/// The package the board's NOR and external RAM share, if any: the first node, in board order, whose flash and RAM roles
/// fit one package.
#[must_use]
pub fn one_package(b: &Board) -> Option<OnePackage> {
    let (part, p) = b.nodes.iter().find_map(|n| shared_package(n))?;
    Some(OnePackage {
        refdes: part.refdes.value().unwrap_or(""),
        code: p.nokia_code.value().unwrap_or(0),
        desc: p.desc.value().unwrap_or(""),
        die: p.vendor_die.value(),
    })
}

/// A size in `unit`s (`bytes >> shift`), or that it is not known.
fn size<T: FactValue + Into<u64>>(f: &Fact<T>, shift: u32, unit: &str) -> String {
    f.value().map_or_else(
        || String::from("of unknown size"),
        |v| format!("{} {unit}", v.into() >> shift),
    )
}

/// A part's reference designator, or words for one not read.
fn refdes(part: &Part) -> &'static str {
    part.refdes.value().unwrap_or("a part whose position is not read")
}

/// What a part at a flash role holds, as the list names it: `NOR n MiB answering m/d/e` for a NOR die.
fn flash_item(part: &Part) -> String {
    match part.fit.default_part() {
        Some(PartRef::Mem(m)) => match m.nor {
            Some(nor) => {
                let id = nor.jedec.value().map_or_else(
                    || String::from("an id not read"),
                    |j| format!("{:04X}/{:04X}/{:04X}", j.mfr, j.dev, j.ext),
                );
                format!("NOR {} answering {id}", size(&nor.geometry.total_bytes, 20, "MiB"))
            }
            None => format!("{}: a package with no NOR die", refdes(part)),
        },
        Some(PartRef::Nand(n)) => nand_item(n),
        Some(_) => format!("{}: not a memory part", refdes(part)),
        None => format!("{}: nothing fitted", refdes(part)),
    }
}

/// What a part at the RAM role holds: `KIND n KiB` (SRAM, UtRAM; SDRAM and DDR named too, never printed as SRAM).
fn ram_item(part: &Part) -> String {
    match part.fit.default_part() {
        Some(PartRef::Mem(m)) => match m.ram {
            Some(ram) => {
                let kind = match ram.kind.value() {
                    Some(RamKind::Sram) => "SRAM",
                    Some(RamKind::UtRam) => "UtRAM",
                    Some(RamKind::Sdram) => "SDRAM",
                    Some(RamKind::Ddr) => "DDR",
                    None => "RAM",
                };
                format!("{kind} {}", size(&ram.bytes, 10, "KiB"))
            }
            None => format!("{}: a package with no RAM die", refdes(part)),
        },
        Some(_) => format!("{}: not a memory part", refdes(part)),
        None => format!("{}: nothing fitted", refdes(part)),
    }
}

/// A NAND-class device: its kind and size.
fn nand_item(n: &NandPart) -> String {
    let kind = match n.kind.value() {
        Some(NandKind::Raw) => "NAND",
        Some(NandKind::DiskOnChipG3) => "DiskOnChip G3",
        Some(NandKind::OneNand) => "OneNAND",
        Some(NandKind::BehindAdapter) => "NAND (adapter)",
        None => "a NAND-class device",
    };
    format!("{kind} {}", size(&n.bytes, 20, "MiB"))
}

/// A serial EEPROM: `EEPROM n KiB` (in bytes where it is no whole number of KiB).
fn eeprom_item(e: &EepromPart) -> String {
    match e.bytes.value() {
        Some(b) if b % 1024 == 0 => format!("EEPROM {} KiB", b >> 10),
        Some(b) => format!("EEPROM {b} B"),
        None => String::from("EEPROM of unknown size"),
    }
}

/// What a part at an EEPROM role holds.
fn eeprom_role_item(part: &Part) -> String {
    match part.fit.default_part() {
        Some(PartRef::Eeprom(e)) => eeprom_item(e),
        Some(_) => format!("{}: not an EEPROM", refdes(part)),
        None => format!("{}: nothing fitted", refdes(part)),
    }
}

/// What a part at a NAND role holds.
fn nand_role_item(part: &Part) -> String {
    match part.fit.default_part() {
        Some(PartRef::Nand(n)) => nand_item(n),
        Some(_) => format!("{}: not a NAND-class part", refdes(part)),
        None => format!("{}: nothing fitted", refdes(part)),
    }
}

/// A memory role and how the list names what a part at it holds.
type Reader = (fn(&Role) -> bool, fn(&Part) -> String);

/// A node's memory as the list prints it: its flash parts, then its RAM, NAND and serial EEPROM parts, each in part
/// order; equal neighbours counted (`4 x NOR 8 MiB …`); a package the flash and the RAM share named after them; an
/// unknown fact in words, never 0.
fn node_memory(node: &Node) -> String {
    let readers: [Reader; 4] = [
        (is_flash, flash_item),
        (is_ram, ram_item),
        (is_nand, nand_role_item),
        (is_eeprom, eeprom_role_item),
    ];
    let mut runs: Vec<(usize, String)> = Vec::new();
    for (want, item) in readers {
        for (part, _) in node.roles().filter(|(_, r)| want(r)) {
            let i = item(part);
            match runs.last_mut() {
                Some((n, last)) if *last == i => *n += 1,
                _ => runs.push((1, i)),
            }
        }
    }
    if runs.is_empty() {
        return String::from("no memory part in its descriptors");
    }
    let mut out = String::new();
    for (k, (n, i)) in runs.iter().enumerate() {
        if k > 0 {
            out.push_str(", ");
        }
        if *n > 1 {
            let _ = write!(out, "{n} x ");
        }
        out.push_str(i);
    }
    if let Some((part, p)) = shared_package(node) {
        let code = p
            .nokia_code
            .value()
            .map_or_else(|| String::from("(no part code read)"), |c| format!("{c}"));
        let _ = write!(
            out,
            "; one package, {} {code} \"{}\"",
            part.refdes.value().unwrap_or("(no position read)"),
            p.desc.value().unwrap_or("(no description read)")
        );
        if let Some(die) = p.vendor_die.value() {
            let _ = write!(out, " = {die}");
        }
    }
    out
}

fn board_lines(catalogue: &Catalogue, b: &Board, out: &mut String) -> core::fmt::Result {
    writeln!(out, "  {:<10} {}", b.id, b.title)?;
    let node = b.step_node;
    let silicon = node.silicon.id;
    let companion = node.companion().map_or("(none)", |c| c.part.id);
    writeln!(out, "             silicon {silicon}, companion {companion}")?;

    // a one-node board's memory as pinned; with several nodes, each node's after its id
    out.push_str("             memory: ");
    match b.nodes {
        [one] => out.push_str(&node_memory(one)),
        nodes => {
            for (k, n) in nodes.iter().enumerate() {
                if k > 0 {
                    out.push_str("; ");
                }
                write!(out, "{}: {}", n.id, node_memory(n))?;
            }
        }
    }
    out.push('\n');

    out.push_str("             legal for:");
    let mut any = false;
    for (_, f) in catalogue.pairings() {
        if !f.runs_on(b.id) {
            continue;
        }
        let default = f.boards.first().is_some_and(|d| d.id == b.id);
        let designator = f.designator(ngfxe_desc::ImageRole::Mcu).unwrap_or("(no MCU image)");
        write!(out, " {designator}{}", if default { " (its default)" } else { "" })?;
        any = true;
    }
    let min = b.legality.iter().find_map(|l| match l {
        Legality::MinSw { spelled, ev, .. } => Some((*spelled, ev.src())),
        _ => None,
    });
    if !any {
        out.push_str(" no registered product");
    } else if let Some((spelled, src)) = min {
        let src = if src.is_empty() { "its bulletin" } else { src };
        out.push_str(&format!(", MCU SW {spelled} or later ({src})"));
    } else {
        out.push_str(", every build (no minimum MCU SW is documented)");
    }
    out.push('\n');
    Ok(())
}

/// The whole list.
pub(crate) fn board_list(catalogue: &Catalogue) -> String {
    board_list_of(catalogue, catalogue.boards())
}

/// The list of `boards`, each judged against the whole catalogue's pairings.
pub(crate) fn board_list_of(catalogue: &Catalogue, boards: impl Iterator<Item = &'static Board>) -> String {
    let mut out = String::new();
    for b in boards {
        // Writing into a String cannot fail.
        let _ = board_lines(catalogue, b, &mut out);
    }
    out
}
