// SPDX-License-Identifier: MPL-2.0

//! The CBUS master: the master side of the serial link from the UIF block to the UEM companion, five UIF registers at
//! `+0x20`–`+0x30`; state section `upp.cbus`. The target, the UEM's register file, is reached through [`CbusTarget`].
//!
//! A write to UIFCBAR with a start bit latches the device, register, direction and width, clears READY and arms an
//! empty time barrier `bits × bit_ticks` out \[C for the register use, D for the sampling point\]. At the deadline
//! [`Cbus::tick`], in the device phase, samples or fills the data registers, calls the target once and sets READY.
//! READY is derived from `busy`; bit 10 of a write is never stored.
//!
//! Two traps \[C\]: the firmware writes the start bit before the data, so the payload is sampled at completion; and it
//! does not write UIFCBHDR for a transfer of 16 bits or less, so such a write takes UIFCBLDR alone (masked to the
//! width). A read fills both halves, the high one zero below 17 bits (`hw_cbus_read` recombines without a width test).
//!
//! A write waits for its data: one that reaches its deadline with no store to UIFCBLDR since the last write stays
//! busy, and its data bits go out from that store on \[D\]. Every image's `hw_cbus_write` masks the IRQs alone
//! (`0x0010` to the CTSI's `+0x24`), so an FIQ may come between the start bit and the data, and its handler outlasts a
//! transfer \[C\]; the data register's old value would then go to the power chip, a 0 to its watchdog among them, and
//! switch the phone off. The bus has no time limit: its master makes the clock.
//!
//! `hw_cbus_write` emits a bare `0xA0 | reg` (no start bit) for device 5 in 30 of 30 images, and no caller issues it
//! \[C, S\]: it is counted, logged once, and starts nothing. Counters survive a reset.
//!
//! WD2's form ([`CbusForm::Wd2`], the 7610's) has the same registers and READY, and other starts \[C:fw: the 7610's
//! boot code, its routines at `0x3E38`-`0x3EF8` and their callers; its kernel's `cbus.dll`\]. A read starts at a store
//! to UIFCBAR with bit 8, as on the UPP. A write starts at a store with bit 9, its UIFCBDLR's bits 7:5 a field the
//! kernel's driver sets to its caller's value less 7 (7, the UPP's `111`, for a caller's 14; 4 for the boot's A/D
//! conversion), whose use is not read \[U\]: it is kept and acts on nothing. A write with neither start bit, the form
//! most writes take (the boot's switch-off among them), starts at the store of its data to UIFCBLDR, the last of its
//! three stores \[D: a store to UIFCBAR without a start bit would act the same for these programs, which write their
//! data just after it; the data's store is taken \[S\]\]. Either way the length field is the length less 1, and no
//! direction is cross-checked: the two registers do not both carry one.

use ngfxe_emu_bus::{Device, Fidelity, Rung, regs};
use ngfxe_emu_core::{
    Access, AccessAttrs, AccessCtx, CallbackId, Ctx, EffectSink, Effects, MasterId, Origin, ResetKind, Stream, Width,
};

/// UIFCBDLR: CBus Data Length Register (block-relative, the UIF's offsets).
pub const CBDLR: u32 = 0x20;
/// UIFCBAR: CBus Address Register (+ status).
pub const CBAR: u32 = 0x22;
/// UIFCBHDR: CBus High Data Register, bits 31:16.
pub const CBHDR: u32 = 0x24;
/// UIFCBLDR: CBus Low Data Register, bits 15:0.
pub const CBLDR: u32 = 0x26;
/// UIFCBCCR: CBus Clock Control Register.
pub const CBCCR: u32 = 0x30;

/// UIFCBDLR: the encoded length, `actual - 1` \[C\].
pub const DLR_LEN_MASK: u16 = 0x001F;
/// UIFCBDLR bits 7:5 = 0b111 mark a write \[C\].
pub const DLR_WRITE: u16 = 0x00E0;
/// UIFCBAR bits 4:0: the target register \[C\].
pub const AR_REG_MASK: u16 = 0x001F;
/// UIFCBAR bits 7:5: the target device.
pub const AR_DEV_SHIFT: u32 = 5;
/// Its mask.
pub const AR_DEV_MASK: u16 = 0x00E0;
/// UIFCBAR bit 8: start a read \[C\].
pub const AR_START_READ: u16 = 0x0100;
/// UIFCBAR bit 9: start a write \[C\].
pub const AR_START_WRITE: u16 = 0x0200;
/// UIFCBAR bit 10: READY, which the boot's CBUS wait polls \[C\].
pub const AR_READY: u16 = 0x0400;
/// UIFCBAR's L1c contract: the firmware never composes a word above bit 9 \[C\].
pub const AR_LEGAL: u16 = 0x03FF;

/// The device-5 encoding the driver special-cases \[C\].
pub const DEV_QUIRK: u8 = 5;
/// `hw_cbus_wait`'s retry budget, 0x400 \[C\].
pub const POLL_BUDGET: u32 = 1024;
/// The UIF block's slots the table spans (0x00..0x40).
pub const NREGS: usize = 0x21;
/// UIFCBDLR's L1c contract \[C\].
pub const DLR_LEGAL: u16 = 0x00FF;

/// UIFCBCCR's divider by system type, type 1 first \[C\]: `hw_cbus_init`'s jump table (`0x0134B4E4` in 04.08) gives
/// types 1 to 6 (HW_GSM, HW_DAMPS, HW_PDC, HW_CDMA, HW_WCDMA on type 4's arm, HW_TETRA) these dividers; 0 and 7 reach
/// `hw_cbus.c:489`'s assert. It also writes `0x0040` to the CTSI's `+0x36` (`strh r0,[r1,#0x36]` at `0x0134B51A`).
/// RH-20 is type 1 (`hw_set_system_type(1)` at `0x013F11D2`). The register is latched, never interpreted
/// ([`bit_ticks`] gives the bit period).
pub const CCR_DIVS: [u16; 6] = [0x4B, 0x57, 0x6C, 0x66, 0x66, 0x5D];

/// The name the completion barrier's callback is registered under (its id is the node's wiring, [`CbusConfig::cb`]).
pub const CB_COMPLETE_NAME: &str = "cbus-complete";

/// The section's version.
pub const STATE_VERSION: u32 = 2;
/// The section leaf (`upp.cbus` on the UPP node). It reads version 1, the snapshots of 0.4.6 and earlier, which lacks
/// [`Cbus::loaded`] alone.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("cbus", STATE_VERSION).reading_from(1);

/// [`Cbus::completes_at`] of a write that waits for its data.
const WAITS_FOR_DATA: u64 = u64::MAX;

/// Ticks per CBUS bit: 0 for a degenerate argument.
#[must_use]
pub const fn bit_ticks(tick_hz: u64, cbus_hz: u32) -> u32 {
    if tick_hz == 0 || cbus_hz == 0 {
        return 0;
    }
    (tick_hz / cbus_hz as u64) as u32
}

/// Whether UIFCBLDR holds data that no write has sent yet. A section of version 1 does not say: it is read as so, and
/// the write under way then sends what the register holds at its deadline, as it did.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded(pub bool);

impl ngfxe_emu_state::Visit for Loaded {
    fn visit(&mut self, v: &mut dyn ngfxe_emu_state::Visitor) {
        if v.saved_version() == Some(1) {
            self.0 = true;
        } else {
            v.bool(&mut self.0);
        }
    }
}

/// The access context of the store that set the start bit, as `upp.cbus` saves it, replayed to the target at
/// completion.
#[derive(ngfxe_emu_state::Visit, Copy, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "cb->txn_origin.")]
pub struct CbusOrigin {
    /// The store's pc.
    #[state]
    pub pc: u32,
    /// Its link register.
    #[state]
    pub lr: u32,
    /// The launch instant, in node ticks.
    #[state]
    pub now: u64,
    /// The CPU mode.
    #[state]
    pub cpu_mode: u8,
    /// A DMA engine's store.
    #[state]
    pub is_dma: bool,
}

/// The last transaction the engine retired.
#[derive(ngfxe_emu_state::Visit, Copy, Clone, Debug, Default, PartialEq, Eq)]
#[schema(prefix = "cb->last.")]
pub struct CbusTxn {
    /// When it started.
    #[state]
    pub started: u64,
    /// When it retired.
    #[state]
    pub completed: u64,
    /// Its data.
    #[state]
    pub data: u32,
    /// The pc of the store that started it.
    #[state]
    pub origin_pc: u32,
    /// Its device.
    #[state]
    pub device: u8,
    /// Its register.
    #[state]
    pub reg: u8,
    /// Its width in bits.
    #[state]
    pub bits: u8,
    /// A write.
    #[state]
    pub is_write: bool,
    /// A target answered.
    #[state]
    pub had_target: bool,
}

/// One transfer as the master hands it to its target at completion; `origin`'s time is the launch instant in master
/// ticks.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct CbusTransfer {
    /// The store that set the start bit, as the saved `txn_origin` has it.
    pub origin: AccessCtx,
    /// The CBUS device addressed.
    pub device: u8,
    /// The register.
    pub reg: u8,
    /// The actual width in bits.
    pub bits: u8,
}

/// A CBUS slave: the port the master retires into (`docs/architecture/machine.md#ports`). The node implements it over
/// the UEM (`ngfxe_pmic_uem::Uem::cbus_read` and `cbus_write`, whose `Transfer` matches [`CbusTransfer`]);
/// [`CbusTarget::attached`] answers the UEM's devices (1 on the UPP, and a UEMEK's second). A transfer to any other
/// device retires on the fault policy's value, counted and logged.
///
/// [`Cbus::tick`] calls `read` and `write` at completion, in the device phase, never inside a device callback; the
/// target opens its own device bracket and drains it into `sink`, the node's interrupt fabric. The data are
/// right-justified; the master masks them to the width.
pub trait CbusTarget {
    /// Whether a slave answers at `device`.
    fn attached(&self, device: u8) -> bool;
    /// A read transfer retires: the register's value.
    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer) -> u32;
    /// A write transfer of `value` retires.
    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer, value: u32);
}

impl<T: CbusTarget + ?Sized> CbusTarget for &mut T {
    fn attached(&self, device: u8) -> bool {
        (**self).attached(device)
    }
    fn read<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer) -> u32 {
        (**self).read(cx, sink, t)
    }
    fn write<S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, t: &CbusTransfer, value: u32) {
        (**self).write(cx, sink, t, value);
    }
}

/// Which form of transfer a master takes: which stores start one, and what its length register's upper bits say.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Hash)]
pub enum CbusForm {
    /// The UPP's: a store to UIFCBAR with a start bit starts a transfer, bit 8 a read and bit 9 a write, and UIFCBDLR's
    /// bits 7:5 at `111` mark a write \[C\].
    #[default]
    Upp,
    /// WD2's (the module's header): a read at a store to UIFCBAR with bit 8; a write at a store with bit 9, or with
    /// neither start bit at the store of its data to UIFCBLDR; UIFCBDLR's bits 7:5 kept, read by nothing.
    Wd2,
}

/// How the node builds the master; its callback id and instance are the node's wiring (`ngfxe_node_upp::wiring::cbus`
/// on the UPP8M).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct CbusConfig {
    /// The scheduler callback the completion barrier is posted under (`0x10` on the UPP8M).
    pub cb: CallbackId,
    /// The scheduler's `ctx_id` for this instance (0 on the UPP).
    pub inst_id: u16,
    /// Ticks per CBUS bit ([`bit_ticks`]`(machine_hz, 1 MHz)` = 26 on a 26 MHz board); never 0.
    pub bit_ticks: u32,
    /// The form of transfer it takes: the UPP's on every UPP and TIKU board.
    pub form: CbusForm,
}

/// Why [`Cbus::new`] refused.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CbusError {
    /// A zero bit period: an instantaneous READY boots the phone and leaves the boot's READY poll untested.
    ZeroBitPeriod,
}

/// The CBUS master.
#[derive(ngfxe_emu_state::Visit, Clone, Debug, PartialEq, Eq)]
#[schema(prefix = "cb->")]
pub struct Cbus {
    /// UIFCBDLR.
    #[state]
    pub cbdlr: u16,
    /// UIFCBAR as written, without READY.
    #[state]
    pub cbar: u16,
    /// UIFCBHDR.
    #[state]
    pub cbhdr: u16,
    /// UIFCBLDR.
    #[state]
    pub cbldr: u16,
    /// UIFCBCCR, latched ([`CCR_DIVS`]).
    #[state]
    pub cbccr: u16,
    /// UIFCBLDR holds data that no write has sent yet.
    #[state]
    pub loaded: Loaded,
    /// A transfer is in flight (READY clear).
    #[state]
    pub busy: bool,
    /// When it started.
    #[state]
    pub started: u64,
    /// When it retires.
    #[state]
    pub completes_at: u64,
    /// Its device.
    #[state]
    pub txn_device: u8,
    /// Its register.
    #[state]
    pub txn_reg: u8,
    /// Its width in bits.
    #[state]
    pub txn_bits: u8,
    /// A write.
    #[state]
    pub txn_is_write: bool,
    /// The store that started it.
    #[state]
    pub txn_origin: CbusOrigin,
    /// Ticks per CBUS bit.
    #[fact("the CBUS bit period")]
    pub bit_ticks: u32,
    /// The scheduler's `ctx_id` for this instance.
    #[fact("the CBUS scheduler id")]
    pub inst_id: u16,
    /// The last retired transaction.
    #[state]
    pub last: CbusTxn,
    /// Transfers started.
    #[state]
    pub n_started: u64,
    /// Transfers retired.
    #[state]
    pub n_retired: u64,
    /// Reads retired.
    #[state]
    pub n_reads: u64,
    /// Writes retired.
    #[state]
    pub n_writes: u64,
    /// Transfers to a device with nothing attached.
    #[state]
    pub n_no_target: u64,
    /// The device-5 encoding seen.
    #[state]
    pub n_dev5_quirk: u64,
    /// Start bits while busy.
    #[state]
    pub n_overrun: u64,
    /// UIFCBDLR's direction disagreed with UIFCBAR's.
    #[state]
    pub n_dir_mismatch: u64,
    /// Ticks refused inside a device callback.
    #[state]
    pub n_tick_reentrant: u64,
    /// UIFCBAR reads that found READY clear (`hw_cbus_wait`'s retries).
    #[state]
    pub n_busy_polls: u64,
    /// This transfer's busy polls.
    #[state]
    pub txn_polls: u32,
    /// The most any one transfer took.
    #[state]
    pub max_txn_polls: u32,
    /// The barrier's callback id (the node's wiring).
    #[skip(wiring)]
    cb: CallbackId,
    /// The form of transfer it takes (the node's wiring: no state of its own, so the UPP's section is as it was).
    #[skip(wiring)]
    form: CbusForm,
}

impl Cbus {
    /// A fresh master: every register zero, idle (READY set), the counters zero. The node registers its callback
    /// ([`Cbus::register`]).
    ///
    /// # Errors
    ///
    /// [`CbusError::ZeroBitPeriod`] for a zero bit period.
    pub const fn new(cfg: &CbusConfig) -> Result<Cbus, CbusError> {
        if cfg.bit_ticks == 0 {
            return Err(CbusError::ZeroBitPeriod);
        }
        Ok(Cbus {
            cbdlr: 0,
            cbar: 0,
            cbhdr: 0,
            cbldr: 0,
            cbccr: 0,
            loaded: Loaded(false),
            busy: false,
            started: 0,
            completes_at: 0,
            txn_device: 0,
            txn_reg: 0,
            txn_bits: 0,
            txn_is_write: false,
            txn_origin: CbusOrigin {
                pc: 0,
                lr: 0,
                now: 0,
                cpu_mode: 0,
                is_dma: false,
            },
            bit_ticks: cfg.bit_ticks,
            inst_id: cfg.inst_id,
            last: CbusTxn {
                started: 0,
                completed: 0,
                data: 0,
                origin_pc: 0,
                device: 0,
                reg: 0,
                bits: 0,
                is_write: false,
                had_target: false,
            },
            n_started: 0,
            n_retired: 0,
            n_reads: 0,
            n_writes: 0,
            n_no_target: 0,
            n_dev5_quirk: 0,
            n_overrun: 0,
            n_dir_mismatch: 0,
            n_tick_reentrant: 0,
            n_busy_polls: 0,
            txn_polls: 0,
            max_txn_polls: 0,
            cb: cfg.cb,
            form: cfg.form,
        })
    }

    /// The form of transfer it takes.
    #[must_use]
    pub const fn form(&self) -> CbusForm {
        self.form
    }

    /// Binds the barrier's callback `cb` ([`CbusConfig::cb`]) in the node's event queue. The callback is empty: the
    /// barrier only makes the run loop stop at the completion instant.
    ///
    /// # Errors
    ///
    /// The queue's: another handler under the id.
    pub fn register(q: &mut ngfxe_emu_core::EventQueue, cb: CallbackId) -> Result<(), ngfxe_emu_core::SchedError> {
        q.register(cb, CB_COMPLETE_NAME)
    }

    /// The node's `now` at the access.
    fn now(&self, a: &Access) -> u64 {
        crate::clock::ticks(a.time)
    }

    /// READY (UIFCBAR bit 10), without going through MMIO.
    #[must_use]
    pub const fn ready(&self) -> bool {
        !self.busy
    }

    /// When the in-flight transaction retires.
    #[must_use]
    pub const fn completes_at(&self) -> u64 {
        self.completes_at
    }

    /// Arms the barrier `bits × bit_ticks` out, the data phase only (leaving out the address phase is \[S\]). It is
    /// posted through the deferred queue inside a callback, and directly otherwise (outside a callback, or a full
    /// ring).
    fn arm(&mut self, now: u64, fx: &mut Effects) {
        self.started = now;
        self.busy = true;
        self.txn_polls = 0;
        self.n_started += 1;
        self.post(now, fx);
    }

    /// The data bits go out from `now` on: the deadline, and its barrier.
    fn post(&mut self, now: u64, fx: &mut Effects) {
        let dur = u64::from(self.txn_bits) * u64::from(self.bit_ticks);
        self.completes_at = now.wrapping_add(dur);
        if fx.in_callback()
            && dur <= 0xFFFF_FFFF
            && fx.defer_schedule(u64::from(dur as u32), self.cb, self.inst_id).is_ok()
        {
            return;
        }
        fx.post_direct(dur, self.cb, self.inst_id, 0);
    }

    /// The transfer in flight as its target sees it.
    const fn transfer(&self) -> CbusTransfer {
        let o = &self.txn_origin;
        CbusTransfer {
            origin: AccessCtx {
                master: MasterId::MCU,
                origin: Origin {
                    pc: o.pc,
                    lr: o.lr,
                    mode: o.cpu_mode,
                },
                attrs: if o.is_dma { AccessAttrs::DMA } else { AccessAttrs::NONE },
                time: crate::clock::time(o.now),
            },
            device: self.txn_device,
            reg: self.txn_reg,
            bits: self.txn_bits,
        }
    }

    /// Deliver to the target, latch read data, set READY.
    fn retire<T: CbusTarget + ?Sized, S: EffectSink + ?Sized>(&mut self, cx: &mut Ctx, sink: &mut S, target: &mut T) {
        let bits = self.txn_bits;
        let msk = width_mask(bits);
        let had = target.attached(self.txn_device);
        let data;
        if self.txn_is_write {
            let raw = if bits > 16 {
                (u32::from(self.cbhdr) << 16) | u32::from(self.cbldr)
            } else {
                u32::from(self.cbldr)
            };
            data = raw & msk;
            if had {
                let t = self.transfer();
                target.write(cx, sink, &t, data);
            }
            self.loaded = Loaded(false);
            self.n_writes += 1;
        } else {
            data = if had {
                let t = self.transfer();
                target.read(cx, sink, &t) & msk
            } else {
                cx.fx.fault_value(fault_size(bits)) & msk
            };
            self.cbhdr = (data >> 16) as u16;
            self.cbldr = data as u16;
            self.n_reads += 1;
        }
        if !had {
            self.n_no_target += 1;
            cx.fx.print(
                Stream::Stderr,
                format_args!(
                    "[cbus] no target at device {} (reg 0x{:02X}, {} bits, {}) -- answering the fault policy",
                    self.txn_device,
                    self.txn_reg,
                    bits,
                    if self.txn_is_write { "write" } else { "read" }
                ),
            );
        }
        self.last = CbusTxn {
            started: self.started,
            completed: cx.now,
            data,
            origin_pc: self.txn_origin.pc,
            device: self.txn_device,
            reg: self.txn_reg,
            bits,
            is_write: self.txn_is_write,
            had_target: had,
        };
        if self.txn_polls > self.max_txn_polls {
            self.max_txn_polls = self.txn_polls;
        }
        self.busy = false;
        self.n_retired += 1;
    }

    /// Retires the in-flight transaction if `now` has reached its deadline: the SoC's CBUS tick, in the device
    /// phase. Refused, and counted, inside a device callback (retiring calls another device). `sink` is the fabric the
    /// target's bracket drains into.
    pub fn tick<T: CbusTarget + ?Sized, S: EffectSink + ?Sized>(
        &mut self,
        cx: &mut Ctx,
        sink: &mut S,
        now: u64,
        target: &mut T,
    ) {
        if cx.fx.in_callback() {
            self.n_tick_reentrant += 1;
            return;
        }
        if self.busy && now >= self.completes_at {
            if self.txn_is_write && !self.loaded.0 {
                self.completes_at = WAITS_FOR_DATA;
            } else {
                self.retire(cx, sink, target);
            }
        }
    }

    /// The earliest `now` at which [`Cbus::tick`] does anything: the deadline while busy, never when idle or while a
    /// write waits for its data, and at once while a callback is open (the tick counts that).
    #[must_use]
    pub const fn tick_due(&self, in_callback: bool) -> u64 {
        if in_callback {
            return 0;
        }
        if self.busy { self.completes_at } else { u64::MAX }
    }

    // --- the registers ---------------------------------------------------------------------------------------------

    /// UIFCBDLR is write-only: the firmware never loads it; a read is counted apart from an unknown offset.
    fn wr_cbdlr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.cbdlr = v as u16;
    }

    /// UIFCBAR: READY derived from `busy`; a read that finds it busy is one retry of `hw_cbus_wait`.
    fn rd_cbar(&mut self, _: &Access, _: &mut Effects) -> u32 {
        if self.busy {
            self.n_busy_polls += 1;
            self.txn_polls = self.txn_polls.wrapping_add(1);
        }
        u32::from(self.cbar) | if self.busy { 0 } else { u32::from(AR_READY) }
    }

    fn wr_cbar(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let w = v as u16;
        // Bit 10 is status and never stored, so a write of 0x0400 cannot fake READY.
        self.cbar = w & !AR_READY;
        let dev = ((w & AR_DEV_MASK) >> AR_DEV_SHIFT) as u8;
        let reg = (w & AR_REG_MASK) as u8;
        let start_rd = w & AR_START_READ != 0;
        let start_wr = w & AR_START_WRITE != 0;
        if !start_rd && !start_wr {
            // in WD2's form, a write's address: its data's store starts it
            if self.form == CbusForm::Upp && dev == DEV_QUIRK && self.cbdlr & DLR_WRITE == DLR_WRITE {
                self.n_dev5_quirk += 1;
                if self.n_dev5_quirk == 1 {
                    fx.print(
                        Stream::Stderr,
                        format_args!(
                            "[cbus] device-5 encoding seen (reg 0x{reg:02X}): no start bit, no transfer started"
                        ),
                    );
                }
            }
            return;
        }
        if start_rd && start_wr {
            fx.print(
                Stream::Stderr,
                format_args!(
                    "[cbus] UIFCBAR 0x{w:04X} sets BOTH start bits; taking it as a write (unobserved encoding)"
                ),
            );
        }
        self.start(a, fx, dev, reg, start_wr);
        if self.form == CbusForm::Upp {
            let dlr_says_write = self.cbdlr & DLR_WRITE == DLR_WRITE;
            if dlr_says_write != self.txn_is_write {
                self.n_dir_mismatch += 1;
                fx.print(
                    Stream::Stderr,
                    format_args!(
                        "[cbus] direction mismatch: UIFCBDLR 0x{:04X} says {}, UIFCBAR 0x{:04X} says {}",
                        self.cbdlr,
                        if dlr_says_write { "write" } else { "read" },
                        w,
                        if self.txn_is_write { "write" } else { "read" }
                    ),
                );
            }
        }
        let now = self.now(a);
        self.arm(now, fx);
    }

    /// Latches a transfer to `dev`'s register `reg` started by the store `a`, its width from UIFCBDLR; the caller arms
    /// it.
    fn start(&mut self, a: &Access, fx: &mut Effects, dev: u8, reg: u8, write: bool) {
        if self.busy {
            self.n_overrun += 1;
            fx.print(
                Stream::Stderr,
                format_args!(
                    "[cbus] start bit written while busy (device {dev} reg 0x{reg:02X}) -- superseding the in-flight \
                     transfer"
                ),
            );
        }
        self.txn_device = dev;
        self.txn_reg = reg;
        self.txn_is_write = write;
        self.txn_origin = CbusOrigin {
            pc: a.origin.pc,
            lr: a.origin.lr,
            now: self.now(a),
            cpu_mode: a.origin.mode,
            is_dma: a.is_dma(),
        };
        self.txn_bits = ((self.cbdlr & DLR_LEN_MASK) + 1) as u8;
    }

    fn rd_cbhdr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cbhdr)
    }

    fn wr_cbhdr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.cbhdr = v as u16;
    }

    fn rd_cbldr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cbldr)
    }

    /// The data's store lets a write go on that waits for it. In WD2's form it starts one whose address register holds
    /// no start bit.
    fn wr_cbldr(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        self.cbldr = v as u16;
        self.loaded = Loaded(true);
        if self.busy && self.completes_at == WAITS_FOR_DATA {
            let now = self.now(a);
            self.post(now, fx);
            return;
        }
        if self.form == CbusForm::Wd2 && self.cbar & (AR_START_READ | AR_START_WRITE) == 0 {
            let dev = ((self.cbar & AR_DEV_MASK) >> AR_DEV_SHIFT) as u8;
            let reg = (self.cbar & AR_REG_MASK) as u8;
            self.start(a, fx, dev, reg, true);
            let now = self.now(a);
            self.arm(now, fx);
        }
    }

    /// UIFCBCCR reads back: `hw_buzzer_write` derives the CBUS clock from it \[C\].
    fn rd_cbccr(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(self.cbccr)
    }

    fn wr_cbccr(&mut self, _: &Access, _: &mut Effects, v: u32) {
        self.cbccr = v as u16;
    }

    /// A reset (every kind): cancels the barrier, returns the registers and the engine to their reset values (READY
    /// set, the only one the guest can observe \[D\]) and keeps the counters.
    pub fn reset_with(&mut self, cx: &mut Ctx) {
        let _ = cx.sched.cancel(self.cb, self.inst_id);
        self.cbdlr = 0;
        self.cbar = 0;
        self.cbhdr = 0;
        self.cbldr = 0;
        self.cbccr = 0;
        self.loaded = Loaded(false);
        self.busy = false;
        self.started = 0;
        self.completes_at = 0;
        self.txn_device = 0;
        self.txn_reg = 0;
        self.txn_bits = 0;
        self.txn_is_write = false;
        self.txn_polls = 0;
        self.txn_origin = CbusOrigin::default();
        self.last = CbusTxn::default();
    }

    /// A register's value, side-effect free (never touches `busy`).
    #[must_use]
    pub const fn peek_reg(&self, off: u32) -> u32 {
        match off {
            CBDLR => self.cbdlr as u32,
            CBAR => self.cbar as u32 | if self.busy { 0 } else { AR_READY as u32 },
            CBHDR => self.cbhdr as u32,
            CBLDR => self.cbldr as u32,
            CBCCR => self.cbccr as u32,
            _ => 0,
        }
    }

    /// The master's report: one line (`cbus …`).
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report(&self, f: &mut dyn core::fmt::Write) -> core::fmt::Result {
        writeln!(
            f,
            "cbus      transfers={} ({} ticks a bit)  busy-polls={} (at most {} in one transfer, of {})",
            self.n_retired, self.bit_ticks, self.n_busy_polls, self.max_txn_polls, POLL_BUDGET
        )
    }
}

/// The data mask of a transfer of `bits`: a CBUS transfer or a serial port's frame.
pub(crate) const fn width_mask(bits: u8) -> u32 {
    if bits >= 32 { 0xFFFF_FFFF } else { (1u32 << bits) - 1 }
}

/// The byte size the fault policy is asked about for a transfer of `bits`.
const fn fault_size(bits: u8) -> u8 {
    if bits <= 8 {
        1
    } else if bits <= 16 {
        2
    } else {
        4
    }
}

regs! {
    /// The table, indexed by `off >> 1` across the whole UIF block, so the composed UIF is a concatenation. Every other
    /// offset is absent, not reserved: Nokia's map declares no hole in the block.
    pub const REGS: RegTable<Cbus> = "cbus" {
        0x20 UIFCBDLR L1 warn(DLR_LEGAL as u32) w(Cbus::wr_cbdlr);
        0x22 UIFCBAR  L1 warn(AR_LEGAL as u32) rw(Cbus::rd_cbar, Cbus::wr_cbar);
        0x24 UIFCBHDR L1 warn(0xFFFF) rw(Cbus::rd_cbhdr, Cbus::wr_cbhdr);
        0x26 UIFCBLDR L1 warn(0xFFFF) rw(Cbus::rd_cbldr, Cbus::wr_cbldr);
        0x30 UIFCBCCR L1 warn(0x00FF) rw(Cbus::rd_cbccr, Cbus::wr_cbccr);
    }
}

impl Device for Cbus {
    // Its known-limitations row is `ngfxe-ip-upp::cbus`.
    const FIDELITY: Fidelity = Fidelity {
        device: "cbus",
        rung: Rung::L1,
        target: Rung::L2,
    };

    fn read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        REGS.read(self, a, fx)
    }

    fn write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        REGS.write(self, a, value, fx);
    }

    fn peek(&self, off: u32, _: Width) -> Option<u32> {
        Some(self.peek_reg(off))
    }

    fn reset(&mut self, _: ResetKind, cx: &mut Ctx) {
        self.reset_with(cx);
    }
}
