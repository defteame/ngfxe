// SPDX-License-Identifier: MPL-2.0

//! The DSP's bus over its instance: what `ngfxe-cpu-c55x`'s `C55xBus` and the framework's `StepCrossing` answer for a
//! Lead3 on a node's fabric, as generic code over the node ([`Lead3Host`]). The node's bus type implements both traits
//! as one-line calls of these functions and keeps the I/O path through its blocks, its quiet ports and the clock a
//! crossing moves.
//!
//! The UPP node keeps hand copies (its bus docs say why): its `lle::one_fabric` bus copies these functions, and
//! `Fab::dsp_read_refused` copies [`read`]'s refusals and stalls. Its `tests/lle/bus_copy.rs` holds both equal to
//! this module.
//!
//! The memory view serves both spaces from its stores (data word `w` at byte `2w`, big-endian); no device sits in the
//! DSP's memory. A store that holds a little-endian MCU's halfwords (its NOR, its SDRAM) is read and written by
//! [`read_le`] and [`write_le`], where the data word is the MCU's halfword; the node says which windows those are. The
//! API RAM is not fetched. A fetch reads the flash window's array even while the die answers anything else; that
//! fetch, and any access to a bank the MCU holds, is reported.
//!
//! Faults go back to the core as [`BusFault`]s and are counted in the DSP's view: `Unmapped` where nothing decodes,
//! `Refused` for a write to the flash window or a data read of the die while it answers anything but its array. The
//! rings' gate ([`crate::instance::RingsGate`]) is no fault: an API RAM access while it holds is a `Stall`, counted
//! apart with no read, write, wait or record, and the core undoes its bundle.

use ngfxe_cpu_c55x::regs::PROG_MASK;
use ngfxe_cpu_c55x::{BusFault, Quiet};
use ngfxe_emu_bus::{Stores, words};
use ngfxe_emu_core::trace::tag;
use ngfxe_emu_core::{Ctx, MasterId, Origin, Stream, TraceRec};

use crate::fabric::ANNOUNCE;
use crate::instance::{DspAccessKind, Lead3Instance, MEM, Role};

/// What the DSP's bus asks of the node's blocks.
pub trait Lead3Side {
    /// The system select's latch (the CTSI's SSSR on the UPP); bit 0 drives the rings' gate
    /// ([`crate::instance::RINGS_READY`]).
    fn system_select(&self) -> u16;
    /// Whether a read of the die at offset `off` at `now` answers its array rather than its status.
    fn flash_reads_array(&self, off: u32, now: u64) -> bool;
    /// Whether the die answers its array to every read (no command in progress).
    fn flash_transparent(&self) -> bool;
    /// Whether the DSP holds bank `bank` (the DSP interface's ownership bit).
    fn dsp_owns(&self, bank: u8) -> bool;
    /// Whether no output line waits at the step's end (no net raised or lowered, nothing a sink printed).
    fn lines_quiet(&self) -> bool;
}

/// The node's parts the DSP's bus works on, borrowed together.
pub struct Parts<'a, S: ?Sized> {
    /// The instance whose DSP runs.
    pub dsp: &'a mut Lead3Instance,
    /// The DSP's bus master, named in its trace records.
    pub master: MasterId,
    /// The node's stores.
    pub stores: &'a mut Stores,
    /// The node's context.
    pub cx: &'a mut Ctx,
    /// The node's blocks.
    pub side: &'a S,
}

/// [`Parts`], read only.
pub struct PartsRef<'a, S: ?Sized> {
    /// The instance.
    pub dsp: &'a Lead3Instance,
    /// The node's stores.
    pub stores: &'a Stores,
    /// The node's context.
    pub cx: &'a Ctx,
    /// The node's blocks.
    pub side: &'a S,
}

/// The node a Lead3's bus belongs to, implemented by its bus type. A node with several DSPs answers for the one that
/// runs.
pub trait Lead3Host {
    /// The node's blocks the bus asks.
    type Side: Lead3Side + ?Sized;
    /// The node's parts for the DSP that runs, with its master; `None` without a fabric.
    fn parts(&mut self) -> Option<Parts<'_, Self::Side>>;
    /// The node's parts for the DSP that runs, read only; `None` without a fabric.
    fn parts_ref(&self) -> Option<PartsRef<'_, Self::Side>>;
    /// The node's stores, with or without a fabric.
    fn stores(&self) -> &Stores;
    /// A fetch from the flash window at program byte `a` while the die answers anything but its array (the NOR
    /// tripwire): the node counts it in the instance and announces the first few.
    fn flash_fetch_busy(&mut self, a: u32);
    /// The node's quiet-port accesses so far, for the wait-loop skip ([`quiet`]).
    fn quiet_accesses(&self) -> u64;
}

/// Whether a run-ahead run (`Lead3Instance::ahead`) may cross the machine's step the DSP runs in
/// (`docs/architecture/machine.md#the-rule`): the DSP met no event since the run began and nothing waits at the step's
/// end.
pub fn step_pure<H: Lead3Host + ?Sized>(h: &H) -> bool {
    let Some(p) = h.parts_ref() else { return false };
    let d = p.dsp;
    let Some(a) = d.ahead else { return false };
    let fx = &p.cx.fx;
    !(d.events != a.events
        || fx.touched()
        || fx.has_diags()
        || fx.has_trace()
        || fx.is_live()
        || fx.pending_abort().is_some()
        || !p.side.lines_quiet()
        || p.stores.has_hits()
        || d.code_owed()
        || d.arm_code.owed()
        || d.reg_log.as_ref().is_some_and(|r| !r.is_empty()))
}

/// Reports a fetch of the program bytes `[addr, addr + len)`: its first byte from the flash window while the die
/// answers anything but its array ([`Lead3Host::flash_fetch_busy`]), and its first from a bank the MCU holds (a
/// foreign read). Called at the access the cost model counts (a cache fill or an uncached fetch), so the reports
/// follow the machine's state.
pub fn fetch_reports<H: Lead3Host + ?Sized>(h: &mut H, addr: u32, len: u32) {
    let (busy, foreign) = fetch_report_sites(h, addr, len);
    if let Some(a) = busy {
        h.flash_fetch_busy(a);
    }
    if let (Some((k, a)), Some(p)) = (foreign, h.parts()) {
        p.dsp.foreign_access(&mut p.cx.fx, k, false, a, a);
    }
}

/// A cache fill's wait: one burst read of `bytes` program bytes at `addr` from the region holding them, 16 bits a
/// word (`Lead3Instance::burst_of`). [`fill_wait`] without the reports.
pub fn fill_ticks<H: Lead3Host + ?Sized>(h: &mut H, addr: u32, bytes: u32) -> u64 {
    let Some(p) = h.parts() else { return 0 };
    let d = p.dsp;
    let Some(i) = d.mem_region(addr & PROG_MASK) else {
        return 0;
    };
    d.burst_of(i, u64::from(bytes.div_ceil(2)))
}

/// Where [`fetch_reports`] would report a fetch of `[addr, addr + len)`, with nothing reported: the first busy flash
/// byte, and the first byte from a bank the MCU holds (with the bank). A translated block's fill asks this first.
pub fn fetch_report_sites<H: Lead3Host + ?Sized>(h: &H, addr: u32, len: u32) -> (Option<u32>, Option<(u8, u32)>) {
    let mut busy = None;
    let mut foreign = None;
    let Some(p) = h.parts_ref() else {
        return (None, None);
    };
    let d = p.dsp;
    let view = &d.views[MEM];
    let mut a = addr & PROG_MASK;
    let mut left = u64::from(len.max(1));
    while left > 0 {
        let Some(i) = d.mem_region_peek(a) else { break };
        let Some(r) = view.region(i) else { break };
        match d.role(i) {
            Some(Role::Flash) if busy.is_none() && !p.side.flash_transparent() => busy = Some(a),
            Some(Role::Bank(k)) if foreign.is_none() && !p.side.dsp_owns(k) => {
                foreign = Some((k, a));
            }
            _ => {}
        }
        // the region's bytes from `a` on, then the next region's
        let here = u64::from(r.base) + u64::from(r.size) - u64::from(a);
        if here == 0 || here >= left {
            break;
        }
        left -= here;
        a = a.wrapping_add(here as u32) & PROG_MASK;
    }
    (busy, foreign)
}

/// `C55xBus::fetch`: the program bytes, with no side effect. The core fetches through its pre-decode cache, a process
/// cache that the translator and a restore change, so a fetch's reports are made where the cost model counts the
/// access ([`fetch_reports`]).
pub fn fetch<H: Lead3Host + ?Sized>(h: &mut H, addr: u32, buf: &mut [u8]) -> usize {
    let mut n = 0;
    let Some(p) = h.parts_ref() else { return 0 };
    let d = p.dsp;
    let view = &d.views[MEM];
    while n < buf.len() {
        let a = addr.wrapping_add(n as u32) & PROG_MASK;
        let Some(i) = d.mem_region_peek(a) else { break };
        if !d.roles.get(usize::from(i)).is_some_and(|r| r.fetchable()) {
            break;
        }
        let Some(r) = view.region(i) else { break };
        let Some(b) = r.backing else { break };
        let off = a - r.base;
        let take = ((r.size - off) as usize).min(buf.len() - n);
        let at = b.offset.wrapping_add(off) as usize;
        let Some(src) = p.stores.bytes(b.store).get(at..at + take) else {
            break;
        };
        buf[n..n + take].copy_from_slice(src);
        n += take;
    }
    n
}

/// `C55xBus::read`: one data word. The UPP node's `dsp_read_refused` mirrors its refusals and stalls with nothing
/// counted (`tests/lle/bus_copy.rs`).
///
/// # Errors
///
/// The [`BusFault`] the core takes.
pub fn read<H: Lead3Host + ?Sized>(h: &mut H, word: u32, at: Origin) -> Result<u16, BusFault> {
    read_in::<H, false>(h, word, at)
}

/// [`read`] from a store that holds a little-endian MCU's halfwords: the data word is the MCU's halfword.
///
/// # Errors
///
/// As [`read`].
pub fn read_le<H: Lead3Host + ?Sized>(h: &mut H, word: u32, at: Origin) -> Result<u16, BusFault> {
    read_in::<H, true>(h, word, at)
}

/// [`read`], of a store in the MCU's order (`LE`) or the DSP's.
fn read_in<H: Lead3Host + ?Sized, const LE: bool>(h: &mut H, word: u32, at: Origin) -> Result<u16, BusFault> {
    let b = words::byte_of(word);
    let Some(p) = h.parts() else {
        return Err(BusFault::Unmapped);
    };
    let now = p.cx.now;
    let d = p.dsp;
    let Some(i) = d.mem_region(b) else {
        d.events += 1;
        d.views[MEM].note_fault(at.pc, b, false);
        return Err(BusFault::Unmapped);
    };
    let Some((base, back)) = d.views[MEM].region(i).and_then(|r| r.backing.map(|k| (r.base, k))) else {
        d.events += 1;
        d.views[MEM].note_fault(at.pc, b, false);
        return Err(BusFault::Unmapped);
    };
    let off = back.offset.wrapping_add(b - base);
    // the rings' gate: an API RAM access stalls while SSSR bit 0 is clear
    if d.roles[usize::from(i)] == Role::Api && d.rings_stall(p.side.system_select()) {
        d.events += 1;
        d.n_stalled += 1;
        return Err(BusFault::Stall);
    }
    match d.roles[usize::from(i)] {
        Role::Flash if !p.side.flash_reads_array(off, now) => {
            d.events += 1;
            d.n_flash_read_busy += 1;
            d.views[MEM].note_fault(at.pc, b, false);
            if d.n_flash_read_busy <= u64::from(ANNOUNCE) {
                p.cx.fx.print(
                    Stream::Stderr,
                    format_args!(
                        "[nor] DSP READ of data word 0x{word:06X} at pc=0x{:06X} while the die answers its status: \
                         refused (the DSP stops and reports)",
                        at.pc
                    ),
                );
            }
            return Err(BusFault::Refused);
        }
        Role::Bank(n) if !p.side.dsp_owns(n) => {
            d.foreign_access(&mut p.cx.fx, n, false, b, at.pc);
        }
        _ => {}
    }
    d.views[MEM].counters_mut().n_reads += 1;
    d.wait += d.wait_of(i);
    let at = off as usize;
    match p.stores.bytes(back.store).get(at..at + 2) {
        Some(&[first, second]) => {
            let v = if LE {
                u16::from_le_bytes([first, second])
            } else {
                u16::from_be_bytes([first, second])
            };
            d.observed(DspAccessKind::DataRead, word, v);
            Ok(v)
        }
        _ => Err(BusFault::Unmapped),
    }
}

/// `C55xBus::write`: one data word. A write to a store another master reaches is an event and ends the quiet window;
/// one where the ARM executes owes the ARM its code.
///
/// # Errors
///
/// The [`BusFault`] the core takes.
pub fn write<H: Lead3Host + ?Sized>(h: &mut H, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
    write_in::<H, false>(h, word, value, at)
}

/// [`write()`] into a store that holds a little-endian MCU's halfwords: the MCU reads the data word as its halfword.
///
/// # Errors
///
/// As [`write()`].
pub fn write_le<H: Lead3Host + ?Sized>(h: &mut H, word: u32, value: u16, at: Origin) -> Result<(), BusFault> {
    write_in::<H, true>(h, word, value, at)
}

/// [`write()`], into a store in the MCU's order (`LE`) or the DSP's.
fn write_in<H: Lead3Host + ?Sized, const LE: bool>(
    h: &mut H,
    word: u32,
    value: u16,
    at: Origin,
) -> Result<(), BusFault> {
    let b = words::byte_of(word);
    let Some(p) = h.parts() else {
        return Err(BusFault::Unmapped);
    };
    let d = p.dsp;
    let Some(i) = d.mem_region(b) else {
        d.events += 1;
        d.views[MEM].note_fault(at.pc, b, true);
        return Err(BusFault::Unmapped);
    };
    let Some((base, back, writable)) = d.views[MEM]
        .region(i)
        .and_then(|r| r.backing.map(|k| (r.base, k, r.writable)))
    else {
        d.events += 1;
        d.views[MEM].note_fault(at.pc, b, true);
        return Err(BusFault::Unmapped);
    };
    if !writable {
        d.events += 1;
        d.views[MEM].note_fault(at.pc, b, true);
        return Err(BusFault::Refused);
    }
    let role = d.roles[usize::from(i)];
    // the rings' gate, as for a read
    if role == Role::Api && d.rings_stall(p.side.system_select()) {
        d.events += 1;
        d.n_stalled += 1;
        return Err(BusFault::Stall);
    }
    if let Role::Bank(n) = role
        && !p.side.dsp_owns(n)
    {
        d.foreign_access(&mut p.cx.fx, n, true, b, at.pc);
    }
    d.views[MEM].counters_mut().n_writes += 1;
    d.wait += d.wait_of(i);
    let off = back.offset.wrapping_add(b - base);
    let at_ = off as usize;
    let Some(dst) = p.stores.bytes_mut(back.store).get_mut(at_..at_ + 2) else {
        return Err(BusFault::Unmapped);
    };
    dst.copy_from_slice(&if LE { value.to_le_bytes() } else { value.to_be_bytes() });
    if role.shared() {
        d.events += 1;
        p.cx.fx.touch();
        // DR4T version 2: a write the MCU can see, at the MCU's address
        if p.cx.fx.tracing()
            && let Some(m) = d.mcu_of(i, b)
        {
            p.cx.fx.trace(TraceRec {
                ts: p.cx.now,
                pc: at.pc,
                addr: m,
                value: u32::from(value),
                size: 2,
                is_write: true,
                tag: tag::MEM,
                flags: 0,
                aux: 0,
                lr: 0,
                master: p.master,
            });
        }
    }
    if let Some(m) = d.arm_of(i, b) {
        d.arm_code.push(m, m + 2);
    }
    d.observed(DspAccessKind::DataWrite, word, value);
    Ok(())
}

/// `C55xBus::io_read`'s record for the step observer: a port read the node's I/O path answered.
pub fn io_read_done<H: Lead3Host + ?Sized>(h: &mut H, port: u16, v: u16) {
    if let Some(p) = h.parts() {
        p.dsp.observed(DspAccessKind::IoRead, u32::from(port), v);
    }
}

/// `C55xBus::io_write`'s record for the step observer: a port write the node's I/O path took.
pub fn io_write_done<H: Lead3Host + ?Sized>(h: &mut H, port: u16, value: u16) {
    if let Some(p) = h.parts() {
        p.dsp.observed(DspAccessKind::IoWrite, u32::from(port), value);
    }
}

/// `C55xBus::quiet`: the wait-loop skip's counts (`ngfxe_cpu_c55x::spin`) during a run-ahead run that allows it: the
/// memory view's reads, a plain read's only trace on this bus, and every other access.
pub fn quiet<H: Lead3Host + ?Sized>(h: &mut H) -> Option<Quiet> {
    let p = h.parts_ref()?;
    let d = p.dsp;
    if !d.ahead.is_some_and(|a| a.spin) {
        return None;
    }
    let c = d.views[MEM].counters();
    // a quiet port's access is no event, but a waiting loop makes none
    Some(Quiet {
        reads: c.n_reads,
        other: d.events.wrapping_add(c.n_writes).wrapping_add(h.quiet_accesses()),
    })
}

/// `C55xBus::skip_quiet`: the reads the skip passed over, counted in the memory view as made.
pub fn skip_quiet<H: Lead3Host + ?Sized>(h: &mut H, reads: u64) {
    if let Some(p) = h.parts() {
        let c = p.dsp.views[MEM].counters_mut();
        c.n_reads = c.n_reads.wrapping_add(reads);
    }
}

/// `C55xBus::pass_nops`: whether the repeated-NOP wait (`ngfxe_cpu_c55x::nopwait`) is allowed: the node's knob leaves
/// it on and no step observer is set.
pub fn pass_nops<H: Lead3Host + ?Sized>(h: &mut H) -> bool {
    h.parts_ref()
        .is_some_and(|p| p.dsp.nop_wait.pass && p.dsp.steps.is_none())
}

/// `C55xBus::fetch_wait`: the wait states for fetching `len` program bytes at `addr`, per 16 bits of the region
/// holding `addr`.
pub fn fetch_wait<H: Lead3Host + ?Sized>(h: &mut H, addr: u32, len: u32) -> u64 {
    let Some(p) = h.parts() else { return 0 };
    let d = p.dsp;
    let Some(i) = d.mem_region(addr & PROG_MASK) else {
        return 0;
    };
    d.wait_of(i) * u64::from(len.div_ceil(2))
}

/// `C55xBus::cacheable`: whether the instruction cache serves the program byte at `addr` (`DspTiming::caches` for
/// its region's role).
pub fn cacheable<H: Lead3Host + ?Sized>(h: &mut H, addr: u32) -> bool {
    let Some(p) = h.parts() else { return false };
    let d = p.dsp;
    d.mem_region(addr & PROG_MASK)
        .and_then(|i| d.role(i))
        .is_some_and(|r| d.timing.caches(r))
}

/// `C55xBus::fill_wait`: a cache fill's wait ([`fill_ticks`]), with the fetch's reports ([`fetch_reports`]).
pub fn fill_wait<H: Lead3Host + ?Sized>(h: &mut H, addr: u32, bytes: u32) -> u64 {
    fetch_reports(h, addr, bytes);
    fill_ticks(h, addr, bytes)
}

/// `C55xBus::fetched`: an uncached fetch's reports ([`fetch_reports`]).
pub fn fetched<H: Lead3Host + ?Sized>(h: &mut H, addr: u32, len: u32) {
    fetch_reports(h, addr, len);
}

/// `C55xBus::take_wait`: the data accesses' wait states since the last call.
pub fn take_wait<H: Lead3Host + ?Sized>(h: &mut H) -> u64 {
    h.parts().map_or(0, |p| core::mem::take(&mut p.dsp.wait))
}

/// `C55xBus::may_stall`: whether the rings' gate may stall an access of the next bundle (reading (b), the system
/// select's bit 0 clear).
pub fn may_stall<H: Lead3Host + ?Sized>(h: &mut H) -> bool {
    h.parts_ref().is_some_and(|p| p.dsp.rings_stall(p.side.system_select()))
}

/// `StepCrossing::yield_after_step`: back to the node after a step that leaves code owed to the core, after every step
/// while a step observer is set, and after a run-ahead run's first event in a step, where the node cuts the run's
/// limit to the step's end.
pub fn yield_after_step<H: Lead3Host + ?Sized>(h: &mut H) -> bool {
    h.stores().has_hits()
        || h.parts_ref().is_some_and(|p| {
            let d = p.dsp;
            d.code_owed() || d.steps.is_some() || d.ahead.is_some_and(|a| !a.cut && a.events != d.events)
        })
}
