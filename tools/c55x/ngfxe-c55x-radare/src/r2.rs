// SPDX-License-Identifier: MPL-2.0

//! radare2, run out of process: where it is found, its arguments, one run over a region's bytes (a crash split down to
//! the instruction it crashes on), and its answers (`omj`'s maps, `pdj`'s readings).
//!
//! radare2 is found at `NGFXE_ORACLE_R2` (the executable) or on `PATH` (`radare2`, `r2`) and runs as
//! `-a tms320 -e asm.cpu=c55x -e arch.codealign=1 -n` — radare2 6 refuses an instruction at an odd address unless its
//! `arch.codealign` is 1 ("only recognize as valid instructions aligned to this value"), while the Lead3's program
//! space is byte-addressed with instructions of 1 to 7 bytes (SPRU371F): a setting of stock radare2, not a patch.
//! `-n` (no binary-format loading) maps each region's file raw at its base: without it radare2 6.2.2 recognises a file
//! of more than 64 KiB whose sixteenth byte from the end is `0xE9` or `0xEA` as a PC BIOS image and maps only its last
//! 128 KiB, elsewhere — which RM-37 03.10's flash window happens to be, so every address below its last 128 KiB read
//! as `0xFF` and the comparison failed wholesale \[C\]. The layer checks radare2's own map list (`omj`) and fails on
//! a region not mapped whole at its base.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

use crate::compare::CRASH;

/// How to get radare2, printed with every skip.
pub(crate) const INSTALL: &str = "set NGFXE_ORACLE_R2 to a stock radare2 executable, or put `radare2` on PATH: a \
                                  release build from https://github.com/radareorg/radare2/releases (Windows: the w64 \
                                  zip, unpacked anywhere outside the tree), `apt install radare2`, `brew install \
                                  radare2`, or `git clone https://github.com/radareorg/radare2 && \
                                  radare2/sys/install.sh`; never vendored (LGPL-3.0, a facts-only tool)";

/// radare2: `NGFXE_ORACLE_R2`, else `radare2` or `r2` on `PATH`.
pub(crate) fn find() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("NGFXE_ORACLE_R2").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(p));
    }
    let path = std::env::var_os("PATH")?;
    let exts: &[&str] = if cfg!(windows) { &[".exe", ""] } else { &[""] };
    ["radare2", "r2"].iter().find_map(|name| {
        std::env::split_paths(&path).find_map(|dir| {
            exts.iter().find_map(|e| {
                let p = dir.join(format!("{name}{e}"));
                p.is_file().then_some(p)
            })
        })
    })
}

/// radare2's version line (`-v`'s first), for the report; empty when it does not answer.
pub(crate) fn version(r2: &Path) -> String {
    Command::new(r2)
        .arg("-v")
        .output()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .to_owned()
        })
        .unwrap_or_default()
}

/// radare2's arguments: quiet, the C55x decoder, no colour, every byte address an instruction may start at, and the
/// file mapped raw (`-n`: no binary-format loading; the module docs).
const ARGS: [&str; 11] = [
    "-q",
    "-2",
    "-n",
    "-a",
    "tms320",
    "-e",
    "asm.cpu=c55x",
    "-e",
    "scr.color=0",
    "-e",
    "arch.codealign=1",
];

/// radare2's reading of `bytes` mapped at `base`, at each of `addrs`: offset → (size, text). Fails when radare2's
/// own map list does not show the bytes mapped whole at `base` ([`check_map`]).
pub(crate) fn read(
    r2: &Path,
    dir: &Path,
    tag: &str,
    base: u32,
    bytes: &[u8],
    addrs: &[u32],
) -> Result<BTreeMap<u32, (u32, String)>> {
    let bin = dir.join(format!("{tag}.bin"));
    let script = dir.join(format!("{tag}.r2"));
    std::fs::write(&bin, bytes).context("region bytes")?;
    let len = u32::try_from(bytes.len()).context("a region of 4 GiB")?;
    let mut out = BTreeMap::new();
    let mut mapped = addrs.is_empty();
    // radare2 crashes on some byte strings (`AMOV #0D163h, TAx`): a run that exits abnormally is split in
    // two until the addresses it crashes on stand alone, each read as `CRASH`
    let mut pending: Vec<&[u32]> = vec![addrs];
    while let Some(chunk) = pending.pop() {
        let mut s = String::from("omj\n");
        for a in chunk {
            let _ = writeln!(s, "pdj 1 @ 0x{a:x}");
        }
        std::fs::write(&script, s).context("r2 script")?;
        let run = Command::new(r2)
            .args(ARGS)
            .arg("-m")
            .arg(format!("0x{base:x}"))
            .arg("-i")
            .arg(&script)
            .arg(&bin)
            .output()
            .with_context(|| format!("cannot run {}", r2.display()))?;
        if run.status.success() {
            let stdout = String::from_utf8_lossy(&run.stdout);
            if !mapped {
                check_map(&parse_maps(&stdout), base, len)
                    .with_context(|| format!("{tag}: radare2's map (a tool fault)"))?;
                mapped = true;
            }
            out.append(&mut parse_pdj(&stdout));
        } else if let [one] = chunk {
            out.insert(*one, (0, CRASH.to_owned()));
        } else {
            let (a, b) = chunk.split_at(chunk.len() / 2);
            pending.push(a);
            pending.push(b);
        }
    }
    if !mapped {
        bail!("{tag}: radare2 crashed on every instruction (a tool fault)");
    }
    Ok(out)
}

/// radare2's `omj` answer, the first JSON array of objects with `from` and `to`: each map's (from, to, delta).
fn parse_maps(stdout: &str) -> Vec<(u64, u64, u64)> {
    for line in stdout.lines() {
        let Ok(serde_json::Value::Array(v)) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
            continue;
        };
        let maps: Vec<(u64, u64, u64)> = v
            .iter()
            .filter_map(|o| {
                let get = |k: &str| o.get(k).and_then(serde_json::Value::as_u64);
                Some((get("from")?, get("to")?, get("delta").unwrap_or(0)))
            })
            .collect();
        if !maps.is_empty() {
            return maps;
        }
    }
    Vec::new()
}

/// Whether radare2 mapped `len` bytes whole at `base`: one map, `[base, base + len)`, from the file's first byte.
fn check_map(maps: &[(u64, u64, u64)], base: u32, len: u32) -> Result<()> {
    let want = (u64::from(base), u64::from(base) + u64::from(len) - 1, 0);
    match maps {
        [one] if *one == want => Ok(()),
        _ => bail!(
            "the region [{:#x}, {:#x}] is mapped as {maps:x?} (from, to, delta)",
            want.0,
            want.1
        ),
    }
}

/// radare2's `pdj 1` answers, one JSON array a line: offset → (size, text). The offset is the object's `offset` (the
/// releases before 6) or `addr` (radare2 6's name for it: 6.2.2 prints only `addr`); the text is its `opcode`, else its
/// `disasm`; a line that is not such an array is skipped.
fn parse_pdj(stdout: &str) -> BTreeMap<u32, (u32, String)> {
    let mut map = BTreeMap::new();
    for line in stdout.lines() {
        let line = line.trim();
        if !line.starts_with('[') {
            continue;
        }
        let Ok(serde_json::Value::Array(v)) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(o) = v.first() else { continue };
        let (Some(off), Some(size)) = (
            o.get("offset")
                .or_else(|| o.get("addr"))
                .and_then(serde_json::Value::as_u64),
            o.get("size").and_then(serde_json::Value::as_u64),
        ) else {
            continue;
        };
        let (Ok(off), Ok(size)) = (u32::try_from(off), u32::try_from(size)) else {
            continue;
        };
        let text = o
            .get("opcode")
            .or_else(|| o.get("disasm"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("invalid");
        map.insert(off, (size, text.to_owned()));
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radare2s_answers_parse_line_by_line() {
        // synthetic answers in pdj's shape: the opcode text, else the disasm text; noise lines skipped
        let out = "[{\"offset\":8388864,\"size\":2,\"opcode\":\"mov -0xB, ar6\",\"bytes\":\"3ebe\"}]\n\
                   -- a banner line\n\
                   [{\"offset\":8388866,\"size\":1,\"disasm\":\"invalid\"}]\n\
                   [{\"offset\":8388867}]\n\
                   []\n";
        let m = parse_pdj(out);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&0x80_0100], (2, "mov -0xB, ar6".to_owned()));
        assert_eq!(m[&0x80_0102], (1, "invalid".to_owned()));
    }

    #[test]
    fn radare2_6_names_the_offset_addr() {
        // radare2 6.2.2's pdj: `addr` in place of `offset` (a stock release's own output, the shape copied)
        let out = "[{\"addr\":0,\"esil\":\"\",\"size\":2,\"opcode\":\"swap ac0, ac2\",\"bytes\":\"5e80\"}]\n\
                   ERROR: Cannot shutdown tms320 engine\n\
                   [{\"addr\":2,\"size\":1,\"opcode\":\"nop\",\"bytes\":\"20\"}]\n";
        let m = parse_pdj(out);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&0], (2, "swap ac0, ac2".to_owned()));
        assert_eq!(m[&2], (1, "nop".to_owned()));
    }

    #[test]
    fn a_region_must_be_mapped_whole_at_its_base() {
        // radare2 6.2.2's omj: one raw map, as `-n` gives, and the two maps its BIOS loader makes of a 128 KiB file
        // (synthetic bytes, the shape of a stock release's own output)
        let raw = "[{\"map\":1,\"fd\":3,\"delta\":0,\"from\":8388608,\"to\":8519679,\"perm\":\"r-x\",\"name\":\"\"}]\n\
                   [{\"addr\":8388608,\"size\":1,\"opcode\":\"nop\"}]\n";
        let bios = "[{\"map\":2,\"fd\":3,\"delta\":65536,\"from\":9371648,\"to\":9437183,\"perm\":\"r-x\",\
                    \"name\":\"fmap.bootblk\"},{\"map\":1,\"fd\":3,\"delta\":0,\"from\":9306112,\"to\":9371647,\
                    \"perm\":\"r-x\",\"name\":\"fmap._e000\"}]\n";
        assert_eq!(parse_maps(raw), vec![(0x80_0000, 0x81_FFFF, 0)]);
        assert!(check_map(&parse_maps(raw), 0x80_0000, 0x2_0000).is_ok());
        assert!(check_map(&parse_maps(raw), 0x80_0000, 0x2_0001).is_err());
        assert!(check_map(&parse_maps(raw), 0x80_0104, 0x2_0000).is_err());
        assert_eq!(parse_maps(bios).len(), 2);
        assert!(check_map(&parse_maps(bios), 0x80_0000, 0x2_0000).is_err());
        assert!(check_map(&[], 0x80_0000, 0x2_0000).is_err());
        // the pdj answers still parse beside the map list, and the map list is no answer
        assert_eq!(parse_pdj(raw).len(), 1);
        assert!(parse_pdj(bios).is_empty());
    }
}
