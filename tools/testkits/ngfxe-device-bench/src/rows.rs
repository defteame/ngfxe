// SPDX-License-Identifier: MPL-2.0

//! A block's register table held to a register tool's rows: `(offset, name, access code)`, each a register of that
//! name at that offset, reading and writing as its code says.

use ngfxe_emu_bus::{RegTable, Slot};

/// How the register tool's access code reads, `(reads, writes)`: 3 read-write, 1 read-only, 8, 4 and 2 written (set,
/// clear, a command), 0 none.
pub fn tool_access(code: u32) -> (bool, bool) {
    (matches!(code, 1 | 3), matches!(code, 2 | 3 | 4 | 8))
}

/// Each of the tool's rows is a register of `regs` of that name, reading and writing as [`tool_access`] says; a row
/// the tool marks neither read nor written may be a hole the block map declares reserved.
pub fn assert_tool_rows<T>(regs: &RegTable<T>, rows: &[(u32, &str, u32)]) {
    assert_rows(regs, "", rows, |_, code| tool_access(code));
}

/// Each of the tool's rows is a register of `regs` named as the row, less the tool's `prefix` (an instance's name the
/// tool puts before each register's), reading and writing as `access(offset, code)` says; a row `access` gives neither
/// may be a hole the block map declares reserved.
pub fn assert_rows<T>(
    regs: &RegTable<T>,
    prefix: &str,
    rows: &[(u32, &str, u32)],
    access: impl Fn(u32, u32) -> (bool, bool),
) {
    for &(off, name, code) in rows {
        let want = access(off, code);
        match regs.slot(off) {
            Some(Slot::Reg(s)) => {
                assert_eq!(format!("{prefix}{}", s.name), name, "+0x{off:03X}");
                assert_eq!(
                    (s.read.is_some(), s.write.is_some()),
                    want,
                    "+0x{off:03X} {name}: as code {code}"
                );
            }
            Some(Slot::Reserved) if want == (false, false) => {}
            _ => panic!("+0x{off:03X} {name} is not in the table"),
        }
    }
}
