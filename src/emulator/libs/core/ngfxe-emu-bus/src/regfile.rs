// SPDX-License-Identifier: MPL-2.0

//! Register tables: dispatch through a table indexed by `off >> 1` (byte offset, halfword stride, as Nokia's own
//! dispatcher computes it), never a switch, with exact access counts:
//!
//! * an absent slot is the discovery hook: counted as unknown (`n_unknown_reads/writes` in the context), an unmodelled
//!   data abort naming the device under the ABORT fault policy, and the fault value on a read;
//! * a reserved slot (a hole the block map declares) is counted apart and announced louder (a diagnostic);
//! * a read of a write-only register or a write to a read-only one is counted and announced. An L1c contract (`warn` or
//!   `abort` with a legal mask) announces a write with bits outside the mask; `abort` latches a model stop instead of
//!   writing.
//!
//! The diagnostics are stderr lines, as data ([`ngfxe_emu_core::Diag`]). ACCIF, OSMO and the LCD target dispatch by
//! hand, so they get none of a table's counts.

use ngfxe_emu_core::{Abort, Access, Diag, Effects, FaultPolicy, Rung};

/// What a write outside a register's legal mask does.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u8)]
pub enum Contract {
    /// No contract.
    Off = 0,
    /// Announce it; the write lands.
    Warn = 1,
    /// Announce it and stop the model instead of writing.
    Abort = 2,
}

/// A register's reader.
pub type RegRead<T> = fn(&mut T, &Access, &mut Effects) -> u32;
/// A register's writer.
pub type RegWrite<T> = fn(&mut T, &Access, &mut Effects, u32);

/// One register.
pub struct RegSpec<T> {
    /// Its byte offset.
    pub off: u16,
    /// Nokia's name where there is one.
    pub name: &'static str,
    /// Its rung.
    pub rung: Rung,
    /// Its L1c contract.
    pub contract: Contract,
    /// Its reader; `None`: write-only.
    pub read: Option<RegRead<T>>,
    /// Its writer; `None`: read-only.
    pub write: Option<RegWrite<T>>,
    /// L1c: the bits the firmware may ever write; 0 means no contract declared.
    pub legal_mask: u32,
}

impl<T> Clone for RegSpec<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for RegSpec<T> {}

impl<T> core::fmt::Debug for RegSpec<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RegSpec")
            .field("off", &self.off)
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

/// A register without its accessors: a coverage table's row.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct RegRow {
    /// Its byte offset.
    pub off: u32,
    /// Nokia's name where there is one.
    pub name: &'static str,
    /// Its rung.
    pub rung: Rung,
    /// It has a reader.
    pub read: bool,
    /// It has a writer.
    pub write: bool,
}

/// One slot of a table.
pub enum Slot<T> {
    /// No register: the discovery hook.
    Absent,
    /// A hole the block map declares reserved.
    Reserved,
    /// A register.
    Reg(RegSpec<T>),
}

impl<T> Clone for Slot<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Slot<T> {}

impl<T> core::fmt::Debug for Slot<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Slot::Absent => f.write_str("Absent"),
            Slot::Reserved => f.write_str("Reserved"),
            Slot::Reg(r) => r.fmt(f),
        }
    }
}

/// A device's register table: its name (in every diagnostic) and its slots, indexed by `off >> 1`.
pub struct RegTable<T: 'static> {
    /// The device's name.
    pub name: &'static str,
    /// The slots.
    pub slots: &'static [Slot<T>],
}

impl<T> Clone for RegTable<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for RegTable<T> {}

impl<T> core::fmt::Debug for RegTable<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("RegTable")
            .field("name", &self.name)
            .field("slots", &self.slots.len())
            .finish()
    }
}

impl<T> RegTable<T> {
    /// A table (use [`regs!`](crate::regs)).
    #[must_use]
    pub const fn new(name: &'static str, slots: &'static [Slot<T>]) -> RegTable<T> {
        RegTable { name, slots }
    }

    /// Its registers as plain rows, by offset: what a coverage table reads (reserved holes: [`RegTable::reserved`]).
    pub fn rows(&self) -> impl Iterator<Item = RegRow> + '_ {
        self.slots.iter().filter_map(|s| match s {
            Slot::Absent => None,
            Slot::Reserved => None,
            Slot::Reg(r) => Some(RegRow {
                off: u32::from(r.off),
                name: r.name,
                rung: r.rung,
                read: r.read.is_some(),
                write: r.write.is_some(),
            }),
        })
    }

    /// The offsets of its reserved holes, ascending.
    pub fn reserved(&self) -> impl Iterator<Item = u32> + '_ {
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, s)| matches!(s, Slot::Reserved))
            .map(|(i, _)| (i as u32) << 1)
    }

    /// The slot for `off`, or `None` past the table or on an absent slot.
    #[inline]
    #[must_use]
    pub fn slot(&self, off: u32) -> Option<&Slot<T>> {
        match self.slots.get((off >> 1) as usize) {
            None | Some(Slot::Absent) => None,
            s => s,
        }
    }

    /// The name of the register at `off`, or `None` past the table, on an absent slot or on a reserved hole.
    #[must_use]
    pub fn name_at(&self, off: u32) -> Option<&'static str> {
        match self.slot(off) {
            Some(Slot::Reg(r)) => Some(r.name),
            _ => None,
        }
    }

    fn unknown(&self, a: &Access, fx: &mut Effects, is_write: bool) {
        fx.count_unknown(is_write);
        if fx.fault_policy() == FaultPolicy::Abort {
            fx.abort(Abort {
                addr: a.off,
                pc: a.origin.pc,
                lr: a.origin.lr,
                size: a.size(),
                is_write,
                unmodelled: true,
                bus: false,
                region: self.name,
            });
        }
    }

    /// Dispatches one read.
    pub fn read(&self, dev: &mut T, a: &Access, fx: &mut Effects) -> u32 {
        let fault = fx.fault_value(a.size());
        match self.slot(a.off) {
            None | Some(Slot::Absent) => {
                self.unknown(a, fx, false);
                fault
            }
            Some(Slot::Reserved) => {
                fx.count_reserved();
                fx.diag(Diag::RegReserved {
                    dev: self.name,
                    off: a.off,
                    write: None,
                    pc: a.origin.pc,
                });
                fault
            }
            Some(Slot::Reg(s)) => match s.read {
                Some(rd) => rd(dev, a, fx),
                None => {
                    fx.count_wo_read();
                    fx.diag(Diag::RegWriteOnlyRead {
                        dev: self.name,
                        reg: s.name,
                        off: a.off,
                        pc: a.origin.pc,
                    });
                    fault
                }
            },
        }
    }

    /// Dispatches one write.
    pub fn write(&self, dev: &mut T, a: &Access, value: u32, fx: &mut Effects) {
        let s = match self.slot(a.off) {
            None | Some(Slot::Absent) => {
                self.unknown(a, fx, true);
                return;
            }
            Some(Slot::Reserved) => {
                fx.count_reserved();
                fx.diag(Diag::RegReserved {
                    dev: self.name,
                    off: a.off,
                    write: Some(value),
                    pc: a.origin.pc,
                });
                return;
            }
            Some(Slot::Reg(s)) => s,
        };
        let Some(wr) = s.write else {
            fx.count_ro_write();
            fx.diag(Diag::RegReadOnlyWrite {
                dev: self.name,
                reg: s.name,
                off: a.off,
                value,
                pc: a.origin.pc,
            });
            return;
        };
        // legal_mask 0 means "no contract declared", not "no bits are legal"
        if s.contract != Contract::Off && s.legal_mask != 0 && value & !s.legal_mask != 0 {
            fx.diag(Diag::Contract {
                dev: self.name,
                reg: s.name,
                off: a.off,
                value,
                legal_mask: s.legal_mask,
                pc: a.origin.pc,
            });
            if s.contract == Contract::Abort {
                fx.abort(Abort {
                    addr: a.off,
                    pc: a.origin.pc,
                    lr: a.origin.lr,
                    size: a.size(),
                    is_write: true,
                    unmodelled: false,
                    bus: false,
                    region: self.name,
                });
                return;
            }
        }
        wr(dev, a, fx, value);
    }

    /// 0 for every offset: a table cannot know which readers are side-effect free, so a device a debugger must read
    /// supplies its own [`Device::peek`](crate::Device::peek).
    #[must_use]
    pub const fn peek(&self, off: u32) -> u32 {
        let _ = off;
        0
    }
}

/// The length a table needs for `entries` (the highest offset's index plus one), checking at compile time that every
/// offset is even and unique. For [`regs!`](crate::regs).
#[doc(hidden)]
#[must_use]
pub const fn table_len<T>(entries: &[(u16, Slot<T>)]) -> usize {
    let mut n = 0usize;
    let mut i = 0;
    while i < entries.len() {
        let off = entries[i].0;
        assert!(
            off.is_multiple_of(2),
            "regs!: a register offset is even (the table is indexed by off >> 1)"
        );
        let mut j = i + 1;
        while j < entries.len() {
            assert!(entries[j].0 != off, "regs!: an offset appears twice");
            j += 1;
        }
        let idx = (off >> 1) as usize + 1;
        if idx > n {
            n = idx;
        }
        i += 1;
    }
    n
}

/// Places `entries` at their indices in a table of `N` slots, the rest absent. For [`regs!`](crate::regs).
#[doc(hidden)]
#[must_use]
pub const fn place<T, const N: usize>(entries: &[(u16, Slot<T>)]) -> [Slot<T>; N] {
    let mut t = [const { Slot::Absent }; N];
    let mut i = 0;
    while i < entries.len() {
        t[(entries[i].0 >> 1) as usize] = entries[i].1;
        i += 1;
    }
    t
}

/// Declares a register table, one entry per line, checking at compile time that offsets are even and unique:
///
/// ```
/// use ngfxe_emu_bus::{RegTable, regs};
/// use ngfxe_emu_core::{Access, Effects};
///
/// struct Fake { ctrl: u16, status: u16 }
/// impl Fake {
///     fn ctrl_rd(&mut self, _: &Access, _: &mut Effects) -> u32 { u32::from(self.ctrl) }
///     fn ctrl_wr(&mut self, _: &Access, _: &mut Effects, v: u32) { self.ctrl = v as u16 }
///     fn status_rd(&mut self, _: &Access, _: &mut Effects) -> u32 { u32::from(self.status) }
/// }
///
/// regs! {
///     /// The fake device's registers.
///     const FAKE: RegTable<Fake> = "fake" {
///         0x00 FAKECTRL      L1 warn(0x00FF) rw(Fake::ctrl_rd, Fake::ctrl_wr);
///         0x02 reserved;
///         0x04 FAKESTATUS    L1 off          r(Fake::status_rd);
///         0x06 "FAKEW/FAKER" L1 off          rw(Fake::status_rd, Fake::ctrl_wr);
///     }
/// }
/// assert_eq!(FAKE.slots.len(), 4);
/// assert!(matches!(FAKE.slot(0x06), Some(ngfxe_emu_bus::Slot::Reg(r)) if r.name == "FAKEW/FAKER"));
/// ```
///
/// Each line: the byte offset (even), then `reserved`, or the register's name, its rung (`L0`–`L3`), its contract
/// (`off`, `warn(mask)`, `abort(mask)`) and its accessors (`r(read)`, `w(write)`, `rw(read, write)`, or `none`). The
/// name is an identifier, or a string literal where Nokia's name is not one, such as a register whose read and write
/// ports are two registers: `"WDR/RTCMR"` (the UEM's register `0x12`: WDR written, RTCMR read).
#[macro_export]
macro_rules! regs {
    ($(#[$m:meta])* $vis:vis const $name:ident : RegTable<$t:ty> = $dev:literal { $($body:tt)* }) => {
        $(#[$m])*
        $vis const $name: $crate::RegTable<$t> = $crate::RegTable::new($dev, {
            const ENTRIES: &[(u16, $crate::Slot<$t>)] = &$crate::regs!(@entries $t; []; $($body)*);
            const N: usize = $crate::regfile::table_len(ENTRIES);
            const TABLE: [$crate::Slot<$t>; N] = $crate::regfile::place::<$t, N>(ENTRIES);
            &TABLE
        });
    };
    (@entries $t:ty; [$($out:tt)*]; $off:literal reserved ; $($rest:tt)*) => {
        $crate::regs!(@entries $t; [$($out)* ($off, $crate::Slot::Reserved),]; $($rest)*)
    };
    (@entries $t:ty; [$($out:tt)*]; $off:literal $reg:ident $rung:ident $contract:ident $(($mask:expr))?
        $acc:ident $(($($f:path),*))? ; $($rest:tt)*) => {
        $crate::regs!(@entries $t; [$($out)* ($off, $crate::Slot::Reg($crate::RegSpec {
            off: $off,
            name: stringify!($reg),
            rung: $crate::Rung::$rung,
            contract: $crate::regs!(@contract $contract),
            read: $crate::regs!(@read $acc $(($($f),*))?),
            write: $crate::regs!(@write $acc $(($($f),*))?),
            legal_mask: $crate::regs!(@mask $($mask)?),
        })),]; $($rest)*)
    };
    (@entries $t:ty; [$($out:tt)*]; $off:literal $reg:literal $rung:ident $contract:ident $(($mask:expr))?
        $acc:ident $(($($f:path),*))? ; $($rest:tt)*) => {
        $crate::regs!(@entries $t; [$($out)* ($off, $crate::Slot::Reg($crate::RegSpec {
            off: $off,
            name: $reg,
            rung: $crate::Rung::$rung,
            contract: $crate::regs!(@contract $contract),
            read: $crate::regs!(@read $acc $(($($f),*))?),
            write: $crate::regs!(@write $acc $(($($f),*))?),
            legal_mask: $crate::regs!(@mask $($mask)?),
        })),]; $($rest)*)
    };
    (@entries $t:ty; [$($out:tt)*];) => { [$($out)*] };
    (@contract off) => { $crate::Contract::Off };
    (@contract warn) => { $crate::Contract::Warn };
    (@contract abort) => { $crate::Contract::Abort };
    (@mask) => { 0 };
    (@mask $m:expr) => { $m };
    (@read r($f:path)) => { Some($f) };
    (@read w($f:path)) => { None };
    (@read rw($r:path, $w:path)) => { Some($r) };
    (@read none) => { None };
    (@write r($f:path)) => { None };
    (@write w($f:path)) => { Some($f) };
    (@write rw($r:path, $w:path)) => { Some($w) };
    (@write none) => { None };
}
