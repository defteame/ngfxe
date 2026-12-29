// SPDX-License-Identifier: MPL-2.0

//! The UPP8M's internal boot ROM (8 KiB at `0x0084_0000`).
//!
//! Every byte is a trap (Thumb `0xDEFF`, permanently undefined on ARMv4T) unless an entry is declared. An undeclared
//! entry announces itself the first time the firmware calls it: returning quietly would be a guess that looks like
//! success. No dump of the silicon's ROM exists, so each declared entry does what Nokia's x86 builds of the same
//! firmware put in that call's place.
//!
//! The services are code, not hooks: the jump table at the ROM base (`0x0084_0000..0x0084_001F`, two bytes a slot)
//! branches to Thumb bodies laid at [`BODY_BASE`], which run on the guest CPU and survive snapshots.
//!
//! On a board that knows the ROM's time after a reset (`BoardFacts::start_ms`), every reset starts in code that counts it
//! down and enters the firmware ([`BootRom::add_start`]); on the others the firmware's first instruction comes at once.
//!
//! On every reset the ROM lays the exception vectors ([`VECTORS`]), the first boot checkpoint of
//! `tests/tests/assembled_firmware.rs`.
//!
//! State: the `upp.bootrom` section: the image and the declared entries as facts, each entry's call count, the
//! undeclared entries reached and the trap count. The code a reset starts in is not in it: the board's digest has the
//! time, and a state from before the board knew it loads.

use alloc::format;

use ngfxe_emu_core::{Diag, Effects, Fidelity, ResultCode, Rung, Stream};
use ngfxe_emu_state::{Skip, Visit, Visitor};

/// The ROM's base address.
pub const BASE: u32 = 0x0084_0000;
/// Its size: 8 KiB.
pub const SIZE: u32 = 0x0000_2000;
/// Declared entries it holds, and undeclared ones it remembers.
pub const MAX_ENTRY: usize = 16;
/// Where the service bodies are laid, as an image offset.
pub const BODY_BASE: u32 = 0x0000_0100;
/// Where the body area ends (a Thumb `B` reaches ±2 KiB).
pub const BODY_END: u32 = 0x0000_0800;
/// The length of the code every reset starts in ([`BootRom::add_start`]), at the end of the body area.
const START_LEN: u32 = 24;
/// The `upp.bootrom` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`upp.bootrom` on a one-node board).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("bootrom", STATE_VERSION);

/// The status word the `k = 14` entry (`0x0084_001D`) returns: bits 4 and 7 set, the R&D bit 8 clear. Nokia's x86
/// builds of 2003.06–2005.05 store this constant in place of the ROM call \[C\]; the silicon's value is \[U\]. A die whose
/// firmware shows more of it states its own (`UppRevFacts::boot_rom_status`).
pub const STATUS_NOKIA_HLE: u32 = 0x0090;

/// The known-limitations row of the ROM's time after a reset.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // a board's own number of milliseconds, or none; what the ROM does meanwhile is not modelled
    Fidelity {
        device: "rom.start",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// The eight exception vectors the ROM lays at `0x00–0x1F`: `LDR PC,[PC,#0x18]`, big-endian. Vector `n` takes its
/// target from `0x20 + 4n`, the handler table the firmware copies to RAM `0x20`.
pub const VECTORS: [u8; 0x20] = {
    let mut v = [0u8; 0x20];
    let mut i = 0;
    while i < 0x20 {
        v[i] = 0xE5;
        v[i + 1] = 0x9F;
        v[i + 2] = 0xF0;
        v[i + 3] = 0x18;
        i += 4;
    }
    v
};

/// Thumb `BX LR`, big-endian.
const BX_LR: [u8; 2] = [0x47, 0x70];
/// The trap: Thumb `0xDEFF`.
const TRAP: [u8; 2] = [0xDE, 0xFF];

/// What a declared entry does, saved as its number (the section's format).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[repr(u32)]
pub enum Service {
    /// `BX LR`: returns with r0 as the caller left it.
    RetR0 = 0,
    /// `memmove(r0 = dst, r1 = src, r2 = n)`, returns `dst`.
    Memmove = 1,
    /// Returns r0 = a declared constant.
    RetConst = 2,
}

impl Service {
    /// Its name in the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Service::RetR0 => "ret-r0",
            Service::Memmove => "memmove",
            Service::RetConst => "ret-const",
        }
    }
}

/// A declared entry.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Entry {
    /// As the firmware holds it, Thumb bit included.
    pub addr: u32,
    /// Its name (ours; the firmware carries none).
    pub name: &'static str,
    /// `RetConst`: the value returned; else 0.
    pub ret_r0: u32,
    /// Times the firmware entered it.
    pub calls: u64,
    /// The declared behaviour.
    pub svc: Service,
    /// Image offset of the body; 0 = in the slot.
    pub body_off: u32,
    /// The body's length.
    pub body_len: u32,
}

const NO_ENTRY: Entry = Entry {
    addr: 0,
    name: "",
    ret_r0: 0,
    calls: 0,
    svc: Service::RetR0,
    body_off: 0,
    body_len: 0,
};

/// Why an entry was refused.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum AddError {
    /// Sixteen entries already, or the body area is full.
    Full,
    /// Outside the ROM, or a body outside the jump table.
    Invalid,
}

/// The boot ROM: its image, the entries, the undeclared entries reached and the trap count. The node copies
/// [`BootRom::image`] into the ROM region's store.
#[derive(Clone, Debug)]
pub struct BootRom {
    image: alloc::boxed::Box<[u8; SIZE as usize]>,
    entry: [Entry; MAX_ENTRY],
    nentry: u32,
    body_next: u32,
    /// The code every reset starts in ([`BootRom::add_start`]), as an image offset; 0: none.
    start: u32,
    undeclared: [u32; MAX_ENTRY],
    n_undeclared: u32,
    n_trap: u64,
}

/// The measured service table: every entry the RH-20 firmware enters, with the behaviour Nokia's x86 builds give it.
const UPP8M_SERVICES: [(u32, &str, Service, u32); 9] = [
    (0x0084_0001, "brom_memmove", Service::Memmove, 0),
    (0x0084_000F, "brom_decode", Service::RetR0, 0),
    (0x0084_0011, "brom_encode", Service::RetR0, 0),
    (0x0084_0013, "brom_k9", Service::RetR0, 0),
    (0x0084_0015, "brom_k10", Service::RetR0, 0),
    (0x0084_0017, "brom_k11", Service::RetR0, 0),
    (0x0084_001B, "brom_id8", Service::RetR0, 0),
    (0x0084_001D, "brom_status", Service::RetConst, STATUS_NOKIA_HLE),
    (0x0084_001F, "brom_k15", Service::RetR0, 0),
];

/// The documented 04.08 entries plus the measured `0x17`: the pre-service-table ROM of `--bootrom-legacy`.
const LEGACY_ENTRIES: [(u32, &str); 7] = [
    (0x0084_000F, "bootrom_e0"),
    (0x0084_0011, "bootrom_e1"),
    (0x0084_0013, "bootrom_e2"),
    (0x0084_001B, "bootrom_e3"),
    (0x0084_001D, "bootrom_e4"),
    (0x0084_001F, "bootrom_e5"),
    (0x0084_0017, "bootrom_measured_0x17"),
];

/// `memmove(r0 = dst, r1 = src, r2 = n) -> r0 = dst`, byte-wise, overlap-safe, r4 saved: 46 bytes of Thumb.
const MEMMOVE: [u16; 23] = [
    0xB411, 0x4288, 0xD909, 0x1880, 0x1889, 0x2A00, 0xD00D, 0x3801, 0x3901, 0x780C, 0x7004, 0x3A01, 0xE7F7, 0x2A00,
    0xD005, 0x780C, 0x7004, 0x3001, 0x3101, 0x3A01, 0xE7F7, 0xBC11, 0x4770,
];

impl Default for BootRom {
    fn default() -> Self {
        BootRom::new()
    }
}

impl BootRom {
    /// A ROM of traps with no entries. Callers add entries explicitly: a default set would be a guess.
    #[must_use]
    pub fn new() -> BootRom {
        let mut image = alloc::boxed::Box::new([0u8; SIZE as usize]);
        for pair in image.chunks_exact_mut(2) {
            pair.copy_from_slice(&TRAP);
        }
        BootRom {
            image,
            entry: [NO_ENTRY; MAX_ENTRY],
            nentry: 0,
            body_next: 0,
            start: 0,
            undeclared: [0; MAX_ENTRY],
            n_undeclared: 0,
            n_trap: 0,
        }
    }

    /// A ROM with the measured service table, or with `legacy` (`--bootrom-legacy`) the documented 04.08 stubs.
    #[must_use]
    pub fn for_node(legacy: bool, thumb_return: bool) -> BootRom {
        let mut rom = BootRom::new();
        if legacy {
            rom.add_legacy_entries();
        } else {
            rom.add_upp8m_services();
        }
        if thumb_return {
            rom.preserve_thumb_returns();
        }
        rom
    }

    // Callers on early UPP enter with MOV LR, PC; BX Rs. LR is even, so an interworking return would resume their Thumb
    // instruction stream in ARM.
    fn preserve_thumb_returns(&mut self) {
        const MOV_PC_LR: u16 = 0x46F7;
        for i in 0..self.nentry as usize {
            let e = self.entry[i];
            let return_at = match e.svc {
                Service::RetR0 => (e.addr & !1) - BASE,
                Service::Memmove => e.body_off + e.body_len - 2,
                Service::RetConst => e.body_off + 2,
            };
            self.emit16(return_at, MOV_PC_LR);
        }
    }

    /// Gives the status entry the word of a die that states its own ([`STATUS_NOKIA_HLE`] otherwise). The old ROM
    /// without the service table has no such entry and stays as it is.
    pub fn set_status(&mut self, status: u32) {
        for i in 0..self.nentry as usize {
            if self.entry[i].svc == Service::RetConst {
                self.entry[i].ret_r0 = status;
                self.emit32(self.entry[i].body_off + 4, status);
            }
        }
    }

    /// The laid image (the ROM region's bytes).
    #[must_use]
    pub fn image(&self) -> &[u8; SIZE as usize] {
        &self.image
    }

    /// Declares an entry that returns at once: a `BX LR` at the even address.
    ///
    /// # Errors
    ///
    /// [`AddError::Full`]: sixteen entries already; [`AddError::Invalid`]: an address outside the ROM.
    pub fn add(&mut self, addr: u32, name: &'static str, ret_r0: u32) -> Result<(), AddError> {
        if self.nentry as usize >= MAX_ENTRY {
            return Err(AddError::Full);
        }
        let even = addr & !1;
        if even < BASE || u64::from(even) + 2 > u64::from(BASE) + u64::from(SIZE) {
            return Err(AddError::Invalid);
        }
        let off = (even - BASE) as usize;
        self.image[off..off + 2].copy_from_slice(&BX_LR);
        self.entry[self.nentry as usize] = Entry {
            addr,
            name,
            ret_r0,
            ..NO_ENTRY
        };
        self.nentry += 1;
        Ok(())
    }

    fn emit16(&mut self, off: u32, h: u16) {
        let o = off as usize;
        self.image[o..o + 2].copy_from_slice(&h.to_be_bytes());
    }

    fn emit32(&mut self, off: u32, w: u32) {
        let o = off as usize;
        self.image[o..o + 4].copy_from_slice(&w.to_be_bytes());
    }

    /// Declares an entry with a service laid as Thumb code.
    ///
    /// # Errors
    ///
    /// [`AddError::Full`]: sixteen entries already, or no room for the body; [`AddError::Invalid`]: a body's entry
    /// outside the jump table (a [`Service::RetR0`] entry: as [`BootRom::add`]).
    pub fn add_service(&mut self, addr: u32, name: &'static str, svc: Service, k: u32) -> Result<(), AddError> {
        if svc == Service::RetR0 {
            return self.add(addr, name, 0);
        }
        if self.nentry as usize >= MAX_ENTRY {
            return Err(AddError::Full);
        }
        let even = addr & !1;
        // a body needs a branch in the slot, and the slots are the jump table
        if !(BASE..BASE + 0x20).contains(&even) {
            return Err(AddError::Invalid);
        }
        let slot = even - BASE;
        if self.body_next == 0 {
            self.body_next = BODY_BASE;
        }
        let b = (self.body_next + 3) & !3; // 4-aligned bodies
        let len = match svc {
            Service::Memmove => {
                if b + (MEMMOVE.len() as u32) * 2 > SIZE {
                    return Err(AddError::Full);
                }
                for (i, &h) in MEMMOVE.iter().enumerate() {
                    self.emit16(b + 2 * i as u32, h);
                }
                (MEMMOVE.len() * 2) as u32
            }
            Service::RetConst => {
                // ldr r0,[pc,#0] / bx lr / the literal at b + 4
                self.emit16(b, 0x4800);
                self.emit16(b + 2, 0x4770);
                self.emit32(b + 4, k);
                8
            }
            Service::RetR0 => return Err(AddError::Invalid),
        };
        if b + len > if self.start == 0 { BODY_END } else { self.start } {
            return Err(AddError::Full);
        }
        self.body_next = b + len;
        // Thumb `B` (T2, imm11) from the slot to the body
        let d = (b as i32 - (slot as i32 + 4)) / 2;
        self.emit16(slot, 0xE000 | (d as u32 & 0x7FF) as u16);
        self.entry[self.nentry as usize] = Entry {
            addr,
            name,
            ret_r0: if svc == Service::RetConst { k } else { 0 },
            calls: 0,
            svc,
            body_off: b,
            body_len: len,
        };
        self.nentry += 1;
        Ok(())
    }

    /// Lays the code every reset starts in, at the end of the body area: `steps` instructions of the processor, the ROM's
    /// own time, then the firmware at `entry` in ARM state with r0 zero, as the reset leaves it.
    ///
    /// # Errors
    ///
    /// [`AddError::Full`]: a service's body lies there; [`AddError::Invalid`]: more steps than its counter holds.
    pub fn add_start(&mut self, steps: u64, entry: u32) -> Result<(), AddError> {
        let at = BODY_END - START_LEN;
        if self.body_next > at {
            return Err(AddError::Full);
        }
        // the two loads around the loop are steps too
        let turns = u32::try_from(steps.saturating_sub(2) / 2).map_err(|_| AddError::Invalid)?;
        let code: [u32; START_LEN as usize / 4] = [
            0xE59F_0008,  // ldr r0, turns
            0xE250_0001,  // subs r0, r0, #1
            0x1AFF_FFFD,  // bne the subs
            0xE59F_F000,  // ldr pc, entry
            turns.max(1), // turns
            entry,        // entry
        ];
        for (off, w) in (at..).step_by(4).zip(code) {
            self.emit32(off, w);
        }
        self.start = at;
        Ok(())
    }

    /// Where every reset starts, on a board that knows the ROM's time ([`BootRom::add_start`]); `None`: in the firmware.
    #[must_use]
    pub fn start(&self) -> Option<u32> {
        (self.start != 0).then_some(BASE + self.start)
    }

    /// The measured UPP8M service table; returns how many were declared.
    pub fn add_upp8m_services(&mut self) -> u32 {
        let mut n = 0;
        for (a, name, svc, k) in UPP8M_SERVICES {
            if self.add_service(a, name, svc, k).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// The documented 04.08 set; returns how many were declared.
    pub fn add_legacy_entries(&mut self) -> u32 {
        let mut n = 0;
        for (a, name) in LEGACY_ENTRIES {
            if self.add(a, name, 0).is_ok() {
                n += 1;
            }
        }
        n
    }

    /// The declared entries.
    #[must_use]
    pub fn entries(&self) -> &[Entry] {
        &self.entry[..self.nentry as usize]
    }

    /// The undeclared entries reached, in order.
    #[must_use]
    pub fn undeclared(&self) -> &[u32] {
        &self.undeclared[..(self.n_undeclared as usize).min(MAX_ENTRY)]
    }

    /// Instructions executed at undeclared ROM addresses.
    #[must_use]
    pub const fn traps(&self) -> u64 {
        self.n_trap
    }

    /// Whether `pc` is in the loop that counts the time after a reset: nothing there is for [`BootRom::observe`], so a
    /// batch may run or pass over it.
    #[inline]
    #[must_use]
    pub const fn counting(&self, pc: u32) -> bool {
        let head = BASE + self.start + 4;
        self.start != 0 && (pc == head || pc == head + 4)
    }

    /// Whether `pc` is a declared entry, inside a declared service body or in the code a reset starts in.
    #[must_use]
    pub fn is_declared(&self, pc: u32) -> bool {
        let even = pc & !1;
        if !covers(even) {
            return false;
        }
        let off = even - BASE;
        if self.start != 0 && (self.start..self.start + START_LEN).contains(&off) {
            return true;
        }
        self.entries()
            .iter()
            .any(|e| e.addr & !1 == even || (e.body_len != 0 && off >= e.body_off && off < e.body_off + e.body_len))
    }

    /// Called at each step's tail with the executing pc: counts a declared entry, or records an undeclared one and
    /// announces it once on stderr. True when `pc` is in the ROM.
    pub fn observe(&mut self, pc: u32, fx: &mut Effects) -> bool {
        let even = pc & !1;
        if !covers(even) {
            return false;
        }
        let n = self.nentry as usize;
        if let Some(e) = self.entry[..n].iter_mut().find(|e| e.addr & !1 == even) {
            e.calls += 1;
            return true;
        }
        // inside a declared service body: executing, not entering
        if self.is_declared(even) {
            return true;
        }
        // undeclared: record each once and keep going
        self.n_trap += 1;
        let nu = (self.n_undeclared as usize).min(MAX_ENTRY);
        if self.undeclared[..nu].contains(&even) {
            return true;
        }
        if nu < MAX_ENTRY {
            self.undeclared[nu] = even;
            self.n_undeclared += 1;
            fx.diag(Diag::Line {
                stream: Stream::Stderr,
                text: format!(
                    "BOOTROM  entered UNDECLARED 0x{even:08X} -- no stub and no evidence (no dump of the ROM is \
                     used).  This is a finding."
                ),
            });
        }
        true
    }

    /// The report: the totals, then a row per declared entry and per undeclared one reached.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "bootrom: {} declared entr{}, {} undeclared reached, {} trap(s)",
            self.nentry,
            if self.nentry == 1 { "y" } else { "ies" },
            self.n_undeclared,
            self.n_trap
        )?;
        for e in self.entries() {
            writeln!(
                f,
                "  {:<14} 0x{:08X}  {:<9} calls={}{}",
                e.name,
                e.addr,
                e.svc.name(),
                e.calls,
                if e.calls != 0 { "" } else { "   (never called)" }
            )?;
        }
        if let Some(at) = self.start() {
            writeln!(f, "  {:<14} 0x{at:08X}  (every reset starts here)", "brom_start")?;
        }
        for u in self.undeclared() {
            writeln!(f, "  UNDECLARED     0x{u:08X}")?;
        }
        Ok(())
    }
}

/// Whether `pc` is inside the ROM.
#[inline]
#[must_use]
pub const fn covers(pc: u32) -> bool {
    (pc & !1).wrapping_sub(BASE) < SIZE
}

/// The ROM and the image the machine runs (as the node's store holds it), visited as the `upp.bootrom` section.
pub struct BootRomState<'a> {
    /// The model.
    pub rom: &'a mut BootRom,
    /// The ROM region's bytes.
    pub image: &'a [u8],
}

impl Visit for BootRomState<'_> {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let rom = &mut *self.rom;
        v.field("rom->image");
        if rom.start == 0 {
            v.fact_bytes(self.image, "the boot ROM image");
        } else {
            // as it is without the code a reset starts in
            let mut image = self.image.to_vec();
            for pair in image[rom.start as usize..][..START_LEN as usize].chunks_exact_mut(2) {
                pair.copy_from_slice(&TRAP);
            }
            v.fact_bytes(&image, "the boot ROM image");
        }
        v.field("rom->nentry");
        v.fact(u64::from(rom.nentry), "the number of declared ROM entries");
        v.field("rom->body_next");
        v.fact(u64::from(rom.body_next), "the ROM's service bodies");
        let n = (rom.nentry as usize).min(MAX_ENTRY);
        for e in &mut rom.entry[..n] {
            v.field("e->addr");
            v.fact(u64::from(e.addr), "a declared ROM entry");
            v.skip(Skip::Wiring); // name
            v.field("e->ret_r0");
            v.fact(u64::from(e.ret_r0), "a ROM entry's return value");
            v.field("e->calls");
            v.u64(&mut e.calls);
            v.field("e->svc");
            v.fact(e.svc as u64, "a ROM entry's service");
            v.field("e->body_off");
            v.fact(u64::from(e.body_off), "a ROM service body");
            v.field("e->body_len");
            v.fact(u64::from(e.body_len), "a ROM service body's length");
        }
        v.skip(Skip::Unused); // entries past nentry
        let mut nu = rom.n_undeclared;
        v.field("n");
        v.u32(&mut nu);
        if nu as usize > MAX_ENTRY {
            v.fail(ResultCode::ErrFormat, format!("{nu} undeclared ROM entries"));
            return;
        }
        v.field("rom->undeclared");
        v.u32s(&mut rom.undeclared[..nu as usize]);
        v.skip(Skip::Unused); // undeclared past n
        if v.loading() && v.ok() {
            rom.n_undeclared = nu;
        }
        v.field("rom->n_trap");
        v.u64(&mut rom.n_trap);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::string::String;
    use alloc::vec::Vec;

    /// Undeclared ROM is a trap, not a NOP: every halfword, the last included, is `0xDEFF`.
    #[test]
    fn the_default_is_a_trap() {
        let rom = BootRom::new();
        assert_eq!(rom.entries().len(), 0);
        let img = rom.image();
        for off in (0..64).step_by(2) {
            assert_eq!((img[off], img[off + 1]), (0xDE, 0xFF));
        }
        assert_eq!((img[SIZE as usize - 2], img[SIZE as usize - 1]), (0xDE, 0xFF));
    }

    /// The documented 04.08 entries (six, or more as measured) each hold Thumb `BX LR` and keep the Thumb bit; an
    /// address outside the ROM is refused.
    #[test]
    fn the_declared_entries() {
        let mut rom = BootRom::new();
        let n = rom.add_legacy_entries();
        assert!(n >= 6, "the six documented entries must all be declared");
        assert_eq!(rom.entries().len(), n as usize);
        for k in [
            0x0084_000F,
            0x0084_0011,
            0x0084_0013,
            0x0084_001B,
            0x0084_001D,
            0x0084_001F,
        ] {
            let off = ((k & !1) - BASE) as usize;
            assert_eq!(&rom.image()[off..off + 2], &BX_LR, "{k:#010x}");
        }
        assert_eq!(rom.entries()[0].addr & 1, 1);
        assert_eq!(rom.add(0x0100_0000, "nope", 0), Err(AddError::Invalid));
    }

    /// A pc outside the ROM is ignored; a declared entry counts with or without the Thumb bit; an undeclared one is
    /// recorded once (even) and counted every time.
    #[test]
    fn observe_counts_and_records() {
        let mut rom = BootRom::new();
        let _ = rom.add_legacy_entries();
        let mut fx = Effects::default();
        assert!(!rom.observe(0x0109_0000, &mut fx));
        assert!(rom.observe(0x0084_000E, &mut fx));
        assert!(rom.observe(0x0084_000F, &mut fx));
        assert_eq!(rom.entries()[0].calls, 2);
        assert_eq!(rom.traps(), 0);
        assert!(rom.observe(0x0084_0085, &mut fx));
        assert!(rom.observe(0x0084_0085, &mut fx));
        assert_eq!(rom.undeclared(), &[0x0084_0084]);
        assert_eq!(rom.traps(), 2);
    }

    /// With the service table, k = 1..6 and 12 keep the trap fill and are not declared, nor is anything past the
    /// bodies; entering one records it.
    #[test]
    fn the_undeclared_slots_still_trap() {
        let mut rom = BootRom::new();
        assert_eq!(rom.add_upp8m_services(), 9);
        for off in [0x02, 0x04, 0x06, 0x08, 0x0A, 0x0C, 0x18] {
            assert_eq!(&rom.image()[off..off + 2], &TRAP);
            assert!(!rom.is_declared(BASE + off as u32));
        }
        assert!(!rom.is_declared(BASE + 0x1000));
        assert!(rom.is_declared(BASE));
        assert!(rom.is_declared(BASE + BODY_BASE + 4));
        let mut fx = Effects::default();
        assert!(rom.observe(BASE + 0x0004, &mut fx));
        assert_eq!(rom.undeclared().len(), 1);
    }

    /// A die's own status word goes into the entry's record and its literal, and nothing else moves; the old ROM has no
    /// such entry.
    #[test]
    fn a_die_states_its_own_status_word() {
        let standard = BootRom::for_node(false, false);
        let mut rom = standard.clone();
        rom.set_status(0x0080);
        let st = rom.entries().iter().find(|e| e.name == "brom_status").unwrap();
        assert_eq!((st.body_off, st.ret_r0), (0x130, 0x0080));
        let moved: Vec<usize> = (0..SIZE as usize)
            .filter(|&i| rom.image()[i] != standard.image()[i])
            .collect();
        assert_eq!(moved, [0x137]);
        let legacy = BootRom::for_node(true, false);
        let mut same = legacy.clone();
        same.set_status(0x0080);
        assert_eq!(same.image(), legacy.image());
    }

    /// The laid image: traps everywhere, the jump table's branches, the bodies, the status constant.
    #[test]
    fn the_service_table_is_laid_as_recorded() {
        let rom = BootRom::for_node(false, false);
        assert_eq!(rom.entries().len(), 9);
        let img = rom.image();
        // an undeclared slot traps (k = 1: 0x00840002)
        assert_eq!(&img[2..4], &TRAP);
        // a RET_R0 slot is BX LR (k = 7: 0x0084000E)
        assert_eq!(&img[0x0E..0x10], &BX_LR);
        // the memmove slot branches to the first body at 0x100: (0x100 - 4) / 2 = 0x7E
        assert_eq!(u16::from_be_bytes([img[0], img[1]]), 0xE07E);
        assert_eq!(u16::from_be_bytes([img[0x100], img[0x101]]), 0xB411);
        assert_eq!(u16::from_be_bytes([img[0x12C], img[0x12D]]), 0x4770);
        // the status body follows, 4-aligned at 0x130: ldr r0,[pc,#0]; bx lr; 0x00000090
        let st = rom.entries().iter().find(|e| e.name == "brom_status").unwrap();
        assert_eq!((st.body_off, st.body_len, st.ret_r0), (0x130, 8, STATUS_NOKIA_HLE));
        assert_eq!(&img[0x130..0x138], &[0x48, 0x00, 0x47, 0x70, 0x00, 0x00, 0x00, 0x90]);
        // the status slot (0x1C) branches to 0x130: (0x130 - 0x20) / 2 = 0x88
        assert_eq!(u16::from_be_bytes([img[0x1C], img[0x1D]]), 0xE088);
        assert!(rom.is_declared(0x0084_0101), "inside the memmove body");
        assert!(!rom.is_declared(0x0084_0003), "k = 1 is not declared");
    }

    #[test]
    fn early_upp_services_return_without_exchange() {
        let standard = BootRom::for_node(false, false);
        let early = BootRom::for_node(false, true);
        let changed: Vec<_> = early
            .image()
            .chunks_exact(2)
            .zip(standard.image().chunks_exact(2))
            .enumerate()
            .filter(|(_, (early, standard))| early != standard)
            .map(|(i, (early, standard))| {
                assert_eq!(early, [0x46, 0xF7]);
                assert_eq!(standard, BX_LR);
                2 * i
            })
            .collect();
        assert_eq!(changed, [0x0E, 0x10, 0x12, 0x14, 0x16, 0x1A, 0x1E, 0x12C, 0x132]);
    }

    #[test]
    fn an_undeclared_entry_is_announced_once_and_counted_always() {
        let mut rom = BootRom::for_node(false, false);
        let mut fx = Effects::default();
        assert!(!rom.observe(0x0100_0000, &mut fx));
        assert!(rom.observe(0x0084_0001, &mut fx));
        assert!(rom.observe(0x0084_0102, &mut fx), "a body: executing, not entering");
        assert_eq!(rom.entries()[0].calls, 1);
        assert!(rom.observe(0x0084_0003, &mut fx));
        assert!(rom.observe(0x0084_0002, &mut fx));
        assert_eq!(rom.undeclared(), &[0x0084_0002]);
        assert_eq!(rom.traps(), 2);
        let mut n = 0;
        fx.drain_diags(|_| n += 1);
        assert_eq!(n, 1);
        let mut s = String::new();
        rom.write_report(&mut s).unwrap();
        assert!(s.starts_with("bootrom: 9 declared entries, 1 undeclared reached, 2 trap(s)\n"));
        assert!(s.contains("  brom_memmove   0x00840001  memmove   calls=1\n"));
        assert!(s.ends_with("  UNDECLARED     0x00840002\n"));
    }

    /// The reset's code: its loop of two instructions and the two loads around it are the time asked for; it enters the
    /// firmware, is no undeclared entry, and leaves the services as they were. No service's body reaches it.
    #[test]
    fn the_reset_starts_in_the_roms_own_code() {
        let plain = BootRom::for_node(false, false);
        let mut rom = BootRom::for_node(false, false);
        rom.add_start(15_600_000, 0x0100_00F8).unwrap();
        let at = rom.start().unwrap();
        let off = (at - BASE) as usize;
        assert_eq!((at % 4, plain.start()), (0, None));
        assert_eq!(rom.entries(), plain.entries());
        assert_eq!(rom.image()[..off], plain.image()[..off]);
        assert_eq!(rom.image()[off + 24..], plain.image()[off + 24..]);
        let word = |i: usize| u32::from_be_bytes(rom.image()[off + 4 * i..][..4].try_into().unwrap());
        assert_eq!((2 + 2 * u64::from(word(4)), word(5)), (15_600_000, 0x0100_00F8));
        let mut fx = Effects::default();
        for pc in [at, at + 4, at + 8, at + 4, at + 8, at + 12] {
            assert!(rom.observe(pc, &mut fx));
        }
        assert_eq!((rom.entries(), rom.traps()), (plain.entries(), 0));
        let mut s = String::new();
        rom.write_report(&mut s).unwrap();
        assert!(
            s.ends_with("  brom_start     0x008407E8  (every reset starts here)\n"),
            "{s}"
        );
        let counting = |rom: &BootRom| {
            (BASE..BASE + SIZE)
                .step_by(4)
                .filter(|&pc| rom.counting(pc))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            (counting(&rom), counting(&plain)),
            (alloc::vec![at + 4, at + 8], Vec::new())
        );
        assert_eq!(rom.add_start(u64::MAX, 0), Err(AddError::Invalid));
        for r in [&mut rom, &mut BootRom::for_node(false, false)] {
            r.body_next = BODY_END - START_LEN;
            let last = r.add_service(BASE + 0x0B, "one more", Service::RetConst, 1);
            assert_eq!(last.is_ok(), r.start().is_none());
        }
        assert_eq!(rom.add_start(4, 0), Ok(()));
        rom.body_next += 2;
        assert_eq!(rom.add_start(4, 0), Err(AddError::Full));
    }

    /// The code a reset starts in is not in the section: it is that of a ROM without one, and each loads the other's.
    #[test]
    fn the_section_says_nothing_of_the_resets_code() {
        let mut plain = BootRom::for_node(false, false);
        let mut timed = plain.clone();
        timed.add_start(15_600_000, 0x0100_00F8).unwrap();
        let images = [&plain.image, &timed.image].map(|i| i.to_vec());
        for rom in [&mut plain, &mut timed] {
            assert!(rom.observe(0x0084_0002, &mut Effects::default()));
        }
        let save = |rom: &mut BootRom, image: &[u8]| {
            ngfxe_emu_state::save(SECTION.name, &mut BootRomState { rom, image }).unwrap()
        };
        let (old, new) = (save(&mut plain, &images[0]), save(&mut timed, &images[1]));
        assert!(old == new);
        let mut fresh = BootRom::for_node(false, false);
        fresh.add_start(15_600_000, 0x0100_00F8).unwrap();
        let mut state = BootRomState {
            rom: &mut fresh,
            image: &images[1],
        };
        ngfxe_emu_state::load(SECTION.name, &mut state, &old).unwrap();
        assert_eq!((fresh.traps(), fresh.start()), (1, timed.start()));
    }

    #[test]
    fn the_section_has_the_recorded_size_and_round_trips() {
        let mut rom = BootRom::for_node(false, false);
        rom.entry[0].calls = 7;
        rom.undeclared[0] = 0x0084_0004;
        rom.n_undeclared = 1;
        rom.n_trap = 3;
        let image = *rom.image();
        let bytes = ngfxe_emu_state::save(
            SECTION.name,
            &mut BootRomState {
                rom: &mut rom,
                image: &image,
            },
        )
        .unwrap();
        // 16 (image) + 8 + 8 + 9 × 48 + 4 + 4 + 8: 476 bytes with no undeclared entry, 480 with one
        assert_eq!(bytes.len(), 480);
        let mut back = BootRom::for_node(false, false);
        ngfxe_emu_state::load(
            SECTION.name,
            &mut BootRomState {
                rom: &mut back,
                image: &image,
            },
            &bytes,
        )
        .unwrap();
        assert_eq!(back.entries()[0].calls, 7);
        assert_eq!(back.undeclared(), &[0x0084_0004]);
        assert_eq!(back.traps(), 3);
        // another ROM is another machine
        let mut legacy = BootRom::for_node(true, false);
        let limg = *legacy.image();
        assert!(
            ngfxe_emu_state::load(
                SECTION.name,
                &mut BootRomState {
                    rom: &mut legacy,
                    image: &limg
                },
                &bytes
            )
            .is_err()
        );
    }
}
