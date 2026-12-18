// SPDX-License-Identifier: MPL-2.0

//! The CBUS target: the framing checks, the register file's dispatch, the bracketed read and write and the peek; on a
//! UEMEK, the same for its second device's file ([`crate::uemek`]).

use super::*;

/// The access a transfer of register `t.reg` makes of a file that declares the register `declared` bits wide: at
/// `off = reg << 1`, 16 bits for a 16-bit register and 8 for any other.
fn cbus_access(t: &Transfer, declared: u8, kind: AccessKind) -> Access {
    let width = if declared == 16 { Width::W16 } else { Width::W8 };
    Access::new(&t.origin, AddrSpace::Data, u32::from(t.reg) << 1, width, kind)
}

impl Uem {
    /// The framing checks, counted and printed. A wrong device or a register past `MAX_CBUS_REGS` refuses the
    /// transfer. A width other than the declared one is counted and the transfer goes on at the declared width (a
    /// later build picks one register's width at run time).
    fn cbus_ok(&mut self, fx: &mut Effects, device: u8, reg: u8, bits: u8, what: &str) -> bool {
        let own = crate::CBUS_DEVICE;
        if device != own {
            self.n_bad_device = self.n_bad_device.wrapping_add(1);
            fx.print(
                Stream::Stderr,
                format_args!("[uem] CBUS {what} to device {device}; this UEM is device {own}"),
            );
            return false;
        }
        let Some(&declared) = REG_BITS.get(usize::from(reg)) else {
            self.n_bad_reg = self.n_bad_reg.wrapping_add(1);
            fx.print(
                Stream::Stderr,
                format_args!("[uem] CBUS {what} to register 0x{reg:02X}; MAX_CBUS_REGS is {NREGS}"),
            );
            return false;
        };
        if bits != declared {
            self.n_width_mismatch = self.n_width_mismatch.wrapping_add(1);
            let name = reg_name(reg).unwrap_or("(undeclared)");
            fx.print(
                Stream::Stderr,
                format_args!("[uem] CBUS {what} of {name} at {bits} bits; declared width is {declared}"),
            );
        }
        true
    }

    /// The register file's read dispatch, over the backend's table.
    pub(super) fn dispatch_read(&mut self, a: &Access, fx: &mut Effects) -> u32 {
        self.backend.regs().read(self, a, fx)
    }

    /// The register file's write dispatch.
    pub(super) fn dispatch_write(&mut self, a: &Access, value: u32, fx: &mut Effects) {
        self.backend.regs().write(self, a, value, fx);
    }

    /// One register access through the device bracket, outside the address map
    /// (`docs/architecture/machine.md#effects`), for either device's file. It marks the context touched, defers and
    /// counts whatever `dispatch` (the file's handler for `a`) raises or posts, applies the port calls the handler
    /// recorded at its end, and drains the outermost bracket into `sink` before returning.
    fn bracketed<S, P>(
        &mut self,
        cx: &mut Ctx,
        sink: &mut S,
        ports: &mut P,
        a: &Access,
        dispatch: impl FnOnce(&mut Uem, &Access, &mut Effects) -> u32,
    ) -> u32
    where
        S: EffectSink + ?Sized,
        P: UemPorts + ?Sized,
    {
        self.now = cx.now;
        let cb = cx.fx.enter_callback(a.is_write());
        let v = dispatch(self, a, &mut cx.fx);
        self.flush(cx, ports);
        if cx.fx.leave_callback(cb) {
            cx.drain(sink);
        }
        v
    }

    /// A CBUS read of register `t.reg`: the framing checks, the count, the register file through the bracket (draining
    /// into `sink`), then the observer. Returns the value unmasked (the master masks it to the transfer's width), 0 for
    /// a refused transfer. A transfer to a UEMEK's second device goes to that device's file.
    pub fn cbus_read<S, P>(&mut self, cx: &mut Ctx, sink: &mut S, ports: &mut P, t: &Transfer) -> u32
    where
        S: EffectSink + ?Sized,
        P: UemPorts + ?Sized,
    {
        if self.second(t.device) {
            return self.second_read(cx, sink, ports, t);
        }
        if !self.cbus_ok(&mut cx.fx, t.device, t.reg, t.bits, "read") {
            return 0;
        }
        self.n_cbus_reads = self.n_cbus_reads.wrapping_add(1);
        let a = cbus_access(t, reg_bits(t.reg), AccessKind::Read);
        let mut v = self.bracketed(cx, sink, ports, &a, Uem::dispatch_read);
        if v != 0 && self.backend.sample_reg() == Some(t.reg) {
            // a burst's sample of the battery: a live source answers last, as for a conversion
            let charge = self.charge_switch(cx.now);
            let stored = self.adc_stored(ADC_CH_VBAT);
            v = u32::from(ports.adc_input(cx, ADC_CH_VBAT, stored, charge) & ADC_MASK);
        }
        ports.observe(cx, &t.origin, t.reg, v, false);
        v
    }

    /// A CBUS write of `value` to register `t.reg`: as [`Uem::cbus_read`], then the outputs' signal for a write to an
    /// output register (`UemPorts::output`).
    pub fn cbus_write<S, P>(&mut self, cx: &mut Ctx, sink: &mut S, ports: &mut P, t: &Transfer, value: u32)
    where
        S: EffectSink + ?Sized,
        P: UemPorts + ?Sized,
    {
        if self.second(t.device) {
            self.second_write(cx, sink, ports, t, value);
            return;
        }
        if !self.cbus_ok(&mut cx.fx, t.device, t.reg, t.bits, "write") {
            return;
        }
        self.n_cbus_writes = self.n_cbus_writes.wrapping_add(1);
        let a = cbus_access(t, reg_bits(t.reg), AccessKind::Write);
        self.bracketed(cx, sink, ports, &a, |uem, a, fx| {
            uem.dispatch_write(a, value, fx);
            0
        });
        ports.observe(cx, &t.origin, t.reg, value, true);
        if (1u32 << t.reg) & OUTPUT_REGS != 0 {
            ports.output(cx, self, t.reg);
        }
    }

    /// The second device's framing checks, counted and printed. A register past `MAX_CBUS_REGS` refuses the transfer;
    /// a width other than a declared register's is counted and the transfer goes on at the declared width; a register
    /// the device does not declare goes on to its table's discovery hook.
    fn second_ok(&mut self, fx: &mut Effects, reg: u8, bits: u8, what: &str) -> bool {
        let Some(ek) = self.uemek.as_mut() else {
            return false;
        };
        if usize::from(reg) >= NREGS {
            ek.n_bad_reg = ek.n_bad_reg.wrapping_add(1);
            fx.print(
                Stream::Stderr,
                format_args!(
                    "[uem] CBUS {what} to device {} register 0x{reg:02X}; MAX_CBUS_REGS is {NREGS}",
                    uemek::SECOND_DEVICE
                ),
            );
            return false;
        }
        let declared = uemek::reg_bits(reg);
        if declared != 0 && bits != declared {
            ek.n_width_mismatch = ek.n_width_mismatch.wrapping_add(1);
            let name = uemek::reg_name(reg).unwrap_or("(undeclared)");
            fx.print(
                Stream::Stderr,
                format_args!(
                    "[uem] CBUS {what} of device {}'s {name} at {bits} bits; declared width is {declared}",
                    uemek::SECOND_DEVICE
                ),
            );
        }
        true
    }

    /// A CBUS read of the second device's register `t.reg` (a UEMEK's device 2): its framing checks, the count, its
    /// file through the bracket, then the observer ([`UemPorts::observe_second`]). 0 for a refused transfer.
    fn second_read<S, P>(&mut self, cx: &mut Ctx, sink: &mut S, ports: &mut P, t: &Transfer) -> u32
    where
        S: EffectSink + ?Sized,
        P: UemPorts + ?Sized,
    {
        if !self.second_ok(&mut cx.fx, t.reg, t.bits, "read") {
            return 0;
        }
        if let Some(ek) = self.uemek.as_mut() {
            ek.n_reads = ek.n_reads.wrapping_add(1);
        }
        let a = cbus_access(t, uemek::reg_bits(t.reg), AccessKind::Read);
        let v = self.bracketed(cx, sink, ports, &a, |uem, a, fx| match uem.uemek.as_mut() {
            Some(ek) => uemek::SECOND_REGS.read(ek, a, fx),
            None => 0,
        });
        ports.observe_second(cx, &t.origin, t.reg, uemek::reg_name(t.reg), v, false);
        v
    }

    /// A CBUS write of `value` to the second device's register `t.reg`: as [`Uem::second_read`], then the outputs'
    /// signal for a write to one of its registers behind the lights ([`uemek::OUTPUT_REGS`], `UemPorts::output`).
    fn second_write<S, P>(&mut self, cx: &mut Ctx, sink: &mut S, ports: &mut P, t: &Transfer, value: u32)
    where
        S: EffectSink + ?Sized,
        P: UemPorts + ?Sized,
    {
        if !self.second_ok(&mut cx.fx, t.reg, t.bits, "write") {
            return;
        }
        if let Some(ek) = self.uemek.as_mut() {
            ek.n_writes = ek.n_writes.wrapping_add(1);
        }
        let a = cbus_access(t, uemek::reg_bits(t.reg), AccessKind::Write);
        self.bracketed(cx, sink, ports, &a, |uem, a, fx| {
            if let Some(ek) = uem.uemek.as_mut() {
                uemek::SECOND_REGS.write(ek, a, value, fx);
            }
            0
        });
        ports.observe_second(cx, &t.origin, t.reg, uemek::reg_name(t.reg), value, true);
        if (1u32 << t.reg) & uemek::OUTPUT_REGS != 0 {
            ports.output(cx, self, t.reg);
        }
    }

    /// The side-effect-free read of the register at device offset `off` at `now`, through the pure readers; 0 for an
    /// absent or write-only slot.
    #[must_use]
    pub fn peek_at(&self, now: u64, off: u32) -> u32 {
        let readable = matches!(
            self.backend.regs().slot(off),
            Some(Slot::Reg(s)) if s.read.is_some()
        );
        match self.backend.readers().get((off >> 1) as usize) {
            Some(Some(r)) if readable => r(self, now),
            _ => 0,
        }
    }
}
